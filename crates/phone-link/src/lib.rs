//! Short-lived, one-visit receiver. The QR supplies a TLS trust anchor and a bearer token.

use base64::{Engine as _, engine::general_purpose};
use bytes::Bytes;
use http_body_util::{BodyExt, Full, Limited};
use hyper::{Method, Request, Response, StatusCode, body::Incoming, header, server::conn::http1};
use hyper_util::rt::{TokioIo, TokioTimer};
use qrcode::{EcLevel, QrCode, render::svg};
use rcgen::{BasicConstraints, CertificateParams, ExtendedKeyUsagePurpose, IsCa, KeyPair, KeyUsagePurpose};
use ring::rand::{SecureRandom as _, SystemRandom};
use rustls::pki_types::PrivatePkcs8KeyDer;
use serde::{Deserialize, Serialize};
use std::{convert::Infallible, io, net::Ipv4Addr, sync::{Arc, Mutex}, time::Duration};
use subtle::ConstantTimeEq as _;
use tokio::{net::TcpListener, sync::oneshot, time::{self, Instant}};
use tokio_rustls::TlsAcceptor;
use zeroize::Zeroizing;

const PAIRING_TIME: Duration = Duration::from_secs(300);
mod bundle;
pub use bundle::{Clip, Visit};
use bundle::{CONTENT_TYPE, MAX_BYTES};
const PATH: &str = "/v1/visit";

type Import = dyn Fn(Visit) -> Result<Receipt, String> + Send + Sync;

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Receipt {
    pub clips: usize,
    pub already_received: bool,
}

#[derive(Clone, Serialize)]
#[serde(tag = "state", rename_all = "camelCase")]
pub enum Status {
    Waiting,
    Receiving,
    Received { receipt: Receipt },
    Failed { message: String },
    Expired,
    Cancelled,
}

pub struct Receiver {
    svg: String,
    inner: Arc<Inner>,
    stop: Option<oneshot::Sender<()>>,
}

struct Inner {
    authorization: Zeroizing<Vec<u8>>,
    status: Mutex<Status>,
    expires: Instant,
    import: Arc<Import>,
}

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
struct Offer {
    version: u8,
    #[serde(default)]
    mixed_visits: bool,
    host: Ipv4Addr,
    port: u16,
    token: String,
    ca_certificate: String,
}

impl Receiver {
    /// Restrict production callers to a chosen private address; loopback is useful for tests.
    pub async fn start(ip: Ipv4Addr, import: impl Fn(Visit) -> Result<Receipt, String> + Send + Sync + 'static) -> Result<Self, String> {
        if !ip.is_private() && !ip.is_loopback() {
            return Err("Choose the desktop’s private Wi-Fi or Ethernet address.".into());
        }
        let listener = TcpListener::bind((ip, 0)).await.map_err(|e| format!("Can’t listen on {ip}: {e}"))?;
        let port = listener.local_addr().map_err(|e| e.to_string())?.port();
        let (acceptor, ca_certificate) = tls(ip).map_err(|_| "Couldn’t start secure pairing.")?;
        let mut secret = Zeroizing::new([0u8; 32]);
        SystemRandom::new().fill(&mut *secret).map_err(|_| "Couldn’t generate a pairing code.")?;
        let token = Zeroizing::new(general_purpose::URL_SAFE_NO_PAD.encode(secret.as_slice()));
        let offer = Offer { version: 1, mixed_visits: true, host: ip, port, token: token.to_string(), ca_certificate };
        let json = Zeroizing::new(serde_json::to_vec(&offer).map_err(|e| e.to_string())?);
        let code = QrCode::with_error_correction_level(&*json, EcLevel::M).map_err(|e| e.to_string())?;
        let svg = code.render::<svg::Color>().min_dimensions(400, 400).build();
        let inner = Arc::new(Inner {
            authorization: Zeroizing::new(format!("Bearer {}", token.as_str()).into_bytes()),
            status: Mutex::new(Status::Waiting),
            expires: Instant::now() + PAIRING_TIME,
            import: Arc::new(import),
        });
        let (stop, stopped) = oneshot::channel();
        tokio::spawn(serve(listener, acceptor, inner.clone(), stopped));
        Ok(Self { svg, inner, stop: Some(stop) })
    }

    pub fn qr_svg(&self) -> &str { &self.svg }

    pub fn status(&self) -> Status { self.inner.status.lock().unwrap().clone() }

    pub fn cancel(&mut self) -> Result<(), &'static str> {
        let mut status = self.inner.status.lock().unwrap();
        if matches!(*status, Status::Receiving) {
            return Err("A visit is already being received.");
        }
        if matches!(*status, Status::Waiting) {
            *status = Status::Cancelled;
        }
        if let Some(stop) = self.stop.take() {
            let _ = stop.send(());
        }
        Ok(())
    }
}

fn tls(ip: Ipv4Addr) -> Result<(TlsAcceptor, String), Box<dyn std::error::Error>> {
    let mut root = CertificateParams::default();
    root.distinguished_name.push(rcgen::DnType::CommonName, "tuldMi temporary pairing");
    root.is_ca = IsCa::Ca(BasicConstraints::Constrained(0));
    root.key_usages = vec![KeyUsagePurpose::KeyCertSign];
    let root_key = KeyPair::generate()?;
    let ca = root.self_signed(&root_key)?;
    let mut leaf = CertificateParams::new(vec![ip.to_string()])?;
    leaf.extended_key_usages = vec![ExtendedKeyUsagePurpose::ServerAuth];
    let key = KeyPair::generate()?;
    let cert = leaf.signed_by(&key, &ca, &root_key)?;
    let config = rustls::ServerConfig::builder_with_provider(rustls::crypto::ring::default_provider().into())
        .with_protocol_versions(&[&rustls::version::TLS13])?
        .with_no_client_auth()
        .with_single_cert(vec![cert.der().clone()], PrivatePkcs8KeyDer::from(key.serialize_der()).into())?;
    Ok((TlsAcceptor::from(Arc::new(config)), general_purpose::STANDARD.encode(ca.der().as_ref())))
}

async fn serve(listener: TcpListener, acceptor: TlsAcceptor, inner: Arc<Inner>, mut stop: oneshot::Receiver<()>) {
    loop {
        let accepted = tokio::select! {
            _ = &mut stop => return,
            _ = time::sleep_until(inner.expires) => {
                *inner.status.lock().unwrap() = Status::Expired;
                return;
            }
            accepted = listener.accept() => accepted,
        };
        let Ok((stream, _)) = accepted else {
            *inner.status.lock().unwrap() = Status::Failed { message: "The connection closed.".into() };
            return;
        };
        let connection = async {
            let stream = time::timeout(Duration::from_secs(4), acceptor.accept(stream)).await
                .map_err(io::Error::other)??;
            let service = hyper::service::service_fn(|req| {
                let inner = inner.clone();
                async move { Ok::<_, Infallible>(receive(req, inner).await) }
            });
            http1::Builder::new().keep_alive(false).timer(TokioTimer::new())
                .header_read_timeout(Duration::from_secs(5))
                .serve_connection(TokioIo::new(stream), service).await.map_err(io::Error::other)
        };
        tokio::select! {
            _ = &mut stop => return,
            _ = connection => {},
        }
        if !matches!(*inner.status.lock().unwrap(), Status::Waiting) { return; }
    }
}

async fn receive(req: Request<Incoming>, inner: Arc<Inner>) -> Response<Full<Bytes>> {
    if req.method() != Method::POST || req.uri().path_and_query().map(|p| p.as_str()) != Some(PATH) {
        return response(StatusCode::NOT_FOUND, "");
    }
    let headers = req.headers();
    let authorized = headers.get(header::AUTHORIZATION)
        .is_some_and(|value| bool::from(value.as_bytes().ct_eq(inner.authorization.as_slice())));
    if !authorized || Instant::now() >= inner.expires { return response(StatusCode::UNAUTHORIZED, ""); }
    let Some(length) = headers.get(header::CONTENT_LENGTH).and_then(|v| v.to_str().ok()).and_then(|v| v.parse::<usize>().ok())
        .filter(|&n| n > 44 && n <= MAX_BYTES) else { return response(StatusCode::PAYLOAD_TOO_LARGE, ""); };
    if headers.get(header::CONTENT_TYPE).and_then(|v| v.to_str().ok()) != Some(CONTENT_TYPE) {
        return response(StatusCode::UNSUPPORTED_MEDIA_TYPE, "");
    }
    {
        let mut status = inner.status.lock().unwrap();
        if !matches!(*status, Status::Waiting) { return response(StatusCode::CONFLICT, ""); }
        *status = Status::Receiving;
    }
    let transfer = TransferGuard(inner.clone());
    let body = time::timeout(Duration::from_secs(120), async {
        let mut incoming = Limited::new(req.into_body(), length);
        let mut bytes = Zeroizing::new(Vec::with_capacity(length));
        while let Some(frame) = incoming.frame().await {
            if let Ok(data) = frame.ok()?.into_data() {
                bytes.extend_from_slice(&data);
            }
        }
        (bytes.len() == length).then_some(bytes)
    }).await;
    let Ok(Some(bytes)) = body else { return fail(&inner, "The visit transfer did not finish."); };
    match tokio::task::spawn_blocking(move || {
        let result = Visit::decode(&bytes).map_err(str::to_owned).and_then(|visit| (transfer.0.import)(visit));
        *transfer.0.status.lock().unwrap() = match &result {
            Ok(receipt) => Status::Received { receipt: receipt.clone() },
            Err(message) => Status::Failed { message: message.clone() },
        };
        result
    }).await {
        Ok(Ok(receipt)) => {
            let json = serde_json::to_string(&receipt).expect("serializing a receipt cannot fail");
            response(StatusCode::OK, &json)
        }
        Ok(Err(_)) => response(StatusCode::UNPROCESSABLE_ENTITY, ""),
        Err(_) => fail(&inner, "Couldn’t save the visit."),
    }
}

struct TransferGuard(Arc<Inner>);

impl Drop for TransferGuard {
    fn drop(&mut self) {
        let mut status = self.0.status.lock().unwrap_or_else(|e| e.into_inner());
        if matches!(*status, Status::Receiving) {
            *status = Status::Failed { message: "The visit transfer did not finish.".into() };
        }
    }
}

fn fail(inner: &Inner, message: &str) -> Response<Full<Bytes>> {
    *inner.status.lock().unwrap() = Status::Failed { message: message.into() };
    response(StatusCode::UNPROCESSABLE_ENTITY, "")
}

fn response(status: StatusCode, body: &str) -> Response<Full<Bytes>> {
    Response::builder().status(status).header(header::CONTENT_TYPE, "application/json")
        .body(Full::new(Bytes::copy_from_slice(body.as_bytes()))).expect("static response headers")
}

// A scanned offer grants one transfer to the local TLS identity shown on the desktop.
pub async fn send(qr: &str, visit: &Visit) -> Result<Receipt, String> {
    if qr.len() > 3072 {
        return Err("This isn’t a tuldMi pairing code.".into());
    }
    let offer: Offer = serde_json::from_str(qr)
        .map_err(|_| "This isn’t a tuldMi pairing code.")?;
    let token = Zeroizing::new(offer.token);
    let key = Zeroizing::new(general_purpose::URL_SAFE_NO_PAD.decode(&*token)
        .map_err(|_| "This pairing code is invalid.")?);
    if offer.version != 1 || !offer.host.is_private() || offer.port == 0 || key.len() != 32
        || offer.ca_certificate.len() > 2048
    {
        return Err("Scan a current code from tuldMi on your desktop.".into());
    }
    if visit.is_mixed() && !offer.mixed_visits {
        return Err("Update tuldMi on the receiving desktop to import a two-microphone visit.".into());
    }
    send_offer(offer.host, offer.port, &token, &offer.ca_certificate, visit).await
}

async fn send_offer(
    host: Ipv4Addr, port: u16, token: &str, certificate: &str, visit: &Visit,
) -> Result<Receipt, String> {
    let ca = general_purpose::STANDARD.decode(certificate)
        .ok().and_then(|der| reqwest::Certificate::from_der(&der).ok())
        .ok_or("The desktop certificate is invalid.")?;
    let client = reqwest::Client::builder()
        .tls_built_in_root_certs(false)
        .add_root_certificate(ca)
        .redirect(reqwest::redirect::Policy::none())
        .no_proxy()
        .connect_timeout(Duration::from_secs(8))
        .timeout(Duration::from_secs(180))
        .build()
        .map_err(|_| "Couldn’t start secure transfer.")?;
    let mut bytes = visit.encode()?;
    let request = client.post(format!("https://{host}:{port}{PATH}"))
        .bearer_auth(token)
        .header(header::CONTENT_TYPE, CONTENT_TYPE)
        .body(std::mem::take(&mut *bytes))
        .build()
        .map_err(|_| "Couldn’t prepare secure transfer.")?;
    // iOS may deny the first connection while presenting its Local Network permission prompt.
    let permission_deadline = Instant::now() + Duration::from_secs(20);
    let response = loop {
        let attempt = request.try_clone().ok_or("Couldn’t prepare secure transfer.")?;
        match client.execute(attempt).await {
            Ok(response) => break response,
            Err(error) if cfg!(target_os = "ios") && error.is_connect() && Instant::now() < permission_deadline => {
                time::sleep(Duration::from_millis(900)).await;
            }
            Err(_) => return Err("Couldn’t reach the desktop securely. Check Wi-Fi and local network access, then scan a fresh code.".into()),
        }
    };
    if response.status() == StatusCode::UNAUTHORIZED {
        return Err("This pairing code has expired. Scan a fresh code.".into());
    }
    if !response.status().is_success() {
        return Err("The desktop could not save the visit. Check its pairing screen.".into());
    }
    let mut response = response;
    let mut receipt = Vec::new();
    while let Some(chunk) = response.chunk().await.map_err(|_| "The desktop receipt was interrupted.")? {
        if chunk.len() > 1024 - receipt.len() {
            return Err("The desktop receipt was invalid.".into());
        }
        receipt.extend_from_slice(&chunk);
    }
    serde_json::from_slice(&receipt).map_err(|_| "Couldn’t read the desktop receipt.".into())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use uuid::Uuid;

    #[test]
    fn reads_base64_with_json_escape_sequences() {
        let raw = br#"{"version":1,"id":"9f644974-fa02-48e9-90bc-27e04d09fb0e","startedAtMs":123,"endedAtMs":125,"clips":[{"offsetMs":0,"durationMs":2,"opus":"\/w=="}]}"#;
        let visit = Visit::decode(raw).unwrap();
        assert_eq!(visit.clips[0].opus.as_slice(), [255]);
    }

    #[tokio::test]
    #[ignore = "requires the guarded Android lab emulator"]
    async fn accepts_android_lab_visit() {
        use std::path::PathBuf;

        // Android's emulator routes this private address to the host namespace's loopback.
        let advertised = Ipv4Addr::new(10, 0, 2, 2);
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let (acceptor, ca_certificate) = tls(advertised).unwrap();
        let mut secret = Zeroizing::new([0u8; 32]);
        SystemRandom::new().fill(&mut *secret).unwrap();
        let token = general_purpose::URL_SAFE_NO_PAD.encode(secret.as_slice());
        let inner = Arc::new(Inner {
            authorization: Zeroizing::new(format!("Bearer {token}").into_bytes()),
            status: Mutex::new(Status::Waiting),
            expires: Instant::now() + Duration::from_secs(90),
            import: Arc::new(|visit| {
                let [clip] = visit.clips.as_slice() else {
                    return Err("Unexpected clip count".into());
                };
                if visit.started_at_ms != 1_780_000_000_000
                    || visit.ended_at_ms != 1_780_000_002_000
                    || clip.offset_ms != 420 || clip.duration_ms != 1_000
                    || !clip.opus.starts_with(b"OggS")
                {
                    return Err("Visit timestamps or Opus payload changed".into());
                }
                Ok(Receipt { clips: 1, already_received: false })
            }),
        });
        let (_stop, stopped) = oneshot::channel();
        let server = tokio::spawn(serve(listener, acceptor, inner.clone(), stopped));
        let offer = Offer { version: 1, mixed_visits: true, host: advertised, port, token, ca_certificate };
        let path = PathBuf::from(std::env::var_os("TULDMI_LAB_OFFER").expect("set lab offer path"));
        let temporary = path.with_extension("part");
        std::fs::write(&temporary, serde_json::to_vec(&offer).unwrap()).unwrap();
        std::fs::rename(temporary, path).unwrap();
        server.await.unwrap();
        assert!(matches!(*inner.status.lock().unwrap(), Status::Received { .. }));
        println!("Android visit reached the desktop receiver with its original timestamps and Opus clip.");
    }

    #[tokio::test]
    async fn tls_pairing_requires_the_qr_identity_and_token_and_accepts_one_visit() {
        let host = Ipv4Addr::LOCALHOST;
        let listener = TcpListener::bind((host, 0)).await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let (acceptor, ca) = tls(host).unwrap();
        let (_, another_ca) = tls(host).unwrap();
        let token = "one-time-test-token";
        let id = Uuid::new_v4();
        let calls = Arc::new(AtomicUsize::new(0));
        let counter = calls.clone();
        let inner = Arc::new(Inner {
            authorization: Zeroizing::new(format!("Bearer {token}").into_bytes()),
            status: Mutex::new(Status::Waiting),
            expires: Instant::now() + Duration::from_secs(10),
            import: Arc::new(move |visit| {
                assert_eq!(visit.id, id);
                assert_eq!(visit.clips[0].offset_ms, 420);
                assert_eq!(visit.clips[0].opus.as_slice(), b"synthetic clip");
                counter.fetch_add(1, Ordering::SeqCst);
                Ok(Receipt { clips: 1, already_received: false })
            }),
        });
        let (_stop, stopped) = oneshot::channel();
        let server = tokio::spawn(serve(listener, acceptor, inner.clone(), stopped));

        let visit = Visit {
            version: 1,
            id,
            started_at_ms: 123_000,
            ended_at_ms: 125_000,
            clips: vec![Clip {
                offset_ms: 420,
                duration_ms: 1_000,
                opus: Zeroizing::new(b"synthetic clip".to_vec()),
                transcript: None,
            }],
        };
        assert!(send_offer(host, port, token, &another_ca, &visit).await.is_err());
        assert!(send_offer(host, port, "wrong-token", &ca, &visit).await.is_err());
        assert_eq!(calls.load(Ordering::SeqCst), 0);
        let receipt = send_offer(host, port, token, &ca, &visit).await.unwrap();
        assert_eq!(receipt, Receipt { clips: 1, already_received: false });
        server.await.unwrap();
        assert!(matches!(*inner.status.lock().unwrap(), Status::Received { .. }));
        assert!(send_offer(host, port, token, &ca, &visit).await.is_err());
        assert_eq!(calls.load(Ordering::SeqCst), 1);
    }
}
