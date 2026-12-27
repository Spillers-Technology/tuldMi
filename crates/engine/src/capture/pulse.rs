//! Linux capture through the PulseAudio protocol, including PipeWire's compatibility server.

use super::{AudioCaptureProvider, CaptureMsg, CaptureStream};
use crate::types::{DeviceInfo, DeviceKind, Source};
use crate::{Error, Result};
use crossbeam_channel::{Receiver, Sender, TryRecvError, TrySendError, bounded, never, select};
use parking_lot::Mutex;
use serde::Deserialize;
use std::io::{self, Read};
use std::os::fd::OwnedFd;
use std::os::unix::net::UnixStream;
use std::process::{Child, Command, ExitStatus, Stdio};
use std::sync::{
    Arc,
    atomic::{AtomicU64, Ordering},
};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

const IO_TICK: Duration = Duration::from_millis(25);
const QUERY_TIMEOUT: Duration = Duration::from_millis(700);
const START_TIMEOUT: Duration = Duration::from_secs(3);
const MIC_FIRST_BUFFER_TIMEOUT: Duration = Duration::from_secs(3);
const MIC_BUFFER_GAP_TIMEOUT: Duration = Duration::from_secs(5);
const DEFAULT_REFRESH: Duration = Duration::from_secs(2);
const QUERY_LIMIT: usize = 2 * 1024 * 1024;
const RATE: u32 = 48_000;

#[derive(Default)]
pub struct PulseProvider {
    defaults: Arc<Mutex<DefaultSnapshot>>,
}

#[derive(Default)]
struct DefaultSnapshot {
    sampled: Option<Instant>,
    refreshing: bool,
    mic: Option<String>,
    system: Option<String>,
}

impl DefaultSnapshot {
    fn update(&mut self, sampled: Instant, inventory: &Inventory) {
        if self.sampled.is_none_or(|previous| previous <= sampled) {
            self.sampled = Some(sampled);
            self.mic = inventory.default_id(Source::Mic);
            self.system = inventory.default_id(Source::System);
        }
    }
}

#[derive(Deserialize)]
struct ServerInfo {
    default_sink_name: Option<String>,
    default_source_name: Option<String>,
}

#[derive(Deserialize)]
struct Endpoint {
    name: String,
    description: Option<String>,
    // pactl uses this key for the monitor's source name on a sink, and for the
    // owning sink name (null or empty on ordinary inputs) on a source.
    monitor_source: Option<String>,
}

struct Device {
    info: DeviceInfo,
    stream_source: String,
}

struct Inventory(Vec<Device>);

fn id_prefix(source: Source) -> &'static str {
    match source {
        Source::Mic => "pulse:source:",
        Source::System => "pulse:sink:",
    }
}

fn device_kind(source: Source) -> DeviceKind {
    match source {
        Source::Mic => DeviceKind::Input,
        Source::System => DeviceKind::Output,
    }
}

impl Inventory {
    fn read(stop: &Receiver<()>) -> Result<Self> {
        let info = query(&["info"], stop)?;
        let sinks = query(&["list", "sinks"], stop)?;
        let sources = query(&["list", "sources"], stop)?;
        Ok(Self::from_endpoints(info, sinks, sources))
    }

    fn from_endpoints(info: ServerInfo, sinks: Vec<Endpoint>, sources: Vec<Endpoint>) -> Self {
        let mut devices = Vec::new();
        let make_device =
            |source, endpoint: &Endpoint, stream_source: &str, default: Option<&str>| Device {
                info: DeviceInfo {
                    id: format!("{}{}", id_prefix(source), endpoint.name),
                    name: endpoint
                        .description
                        .clone()
                        .unwrap_or_else(|| endpoint.name.clone()),
                    kind: device_kind(source),
                    is_default: default == Some(endpoint.name.as_str()),
                },
                stream_source: stream_source.into(),
            };
        for input in &sources {
            if input.monitor_source.as_deref().is_none_or(str::is_empty)
                && !sinks
                    .iter()
                    .any(|sink| sink.monitor_source.as_deref() == Some(input.name.as_str()))
            {
                devices.push(make_device(
                    Source::Mic,
                    input,
                    &input.name,
                    info.default_source_name.as_deref(),
                ));
            }
        }
        for sink in &sinks {
            if let Some(monitor) = sink.monitor_source.as_deref()
                && sources.iter().any(|input| {
                    input.name == monitor
                        && input.monitor_source.as_deref() == Some(sink.name.as_str())
                })
            {
                devices.push(make_device(
                    Source::System,
                    sink,
                    monitor,
                    info.default_sink_name.as_deref(),
                ));
            }
        }
        Self(devices)
    }

    fn select(&self, source: Source, id: Option<&str>) -> Option<&Device> {
        self.0.iter().find(|d| {
            d.info.kind == device_kind(source) && id.map_or(d.info.is_default, |id| d.info.id == id)
        })
    }

    fn default_id(&self, source: Source) -> Option<String> {
        Some(self.select(source, None)?.info.id.clone())
    }
}

impl PulseProvider {
    pub fn new() -> Self {
        Self::default()
    }
}

impl AudioCaptureProvider for PulseProvider {
    fn list_devices(&self) -> Result<Vec<DeviceInfo>> {
        let sampled = Instant::now();
        let inventory = Inventory::read(&never())?;
        self.defaults.lock().update(sampled, &inventory);
        Ok(inventory.0.into_iter().map(|d| d.info).collect())
    }

    fn default_device_id(&self, source: Source) -> Option<String> {
        let mut defaults = self.defaults.lock();
        if !defaults.refreshing
            && defaults
                .sampled
                .is_none_or(|last| last.elapsed() >= DEFAULT_REFRESH)
        {
            defaults.refreshing = true;
            let snapshot = self.defaults.clone();
            if thread::Builder::new()
                .name("tuldmi-pulse-devices".into())
                .spawn(move || {
                    let sampled = Instant::now();
                    let inventory = Inventory::read(&never());
                    let mut snapshot = snapshot.lock();
                    if let Ok(inventory) = inventory {
                        snapshot.update(sampled, &inventory);
                    }
                    snapshot.refreshing = false;
                })
                .is_err()
            {
                defaults.refreshing = false;
            }
        }
        match source {
            Source::Mic => defaults.mic.clone(),
            Source::System => defaults.system.clone(),
        }
    }

    fn open(
        &self,
        source: Source,
        id: Option<&str>,
        tx: Sender<CaptureMsg>,
    ) -> Result<Box<dyn CaptureStream>> {
        if id.is_some_and(|id| !id.starts_with(id_prefix(source))) {
            return Err(Error::Device(
                "the selected device is not a PulseAudio device for this source".into(),
            ));
        }
        let id = id.map(str::to_owned);
        let defaults = self.defaults.clone();
        let (stop, stopped) = bounded(1);
        let dropped = Arc::new(AtomicU64::new(0));
        let count = dropped.clone();
        let thread = thread::Builder::new().name(format!("tuldmi-pulse-{}", source.as_str())).spawn(move || {
            let run = || -> Result<()> {
                let sampled = Instant::now();
                let inventory = Inventory::read(&stopped)?;
                defaults.lock().update(sampled, &inventory);
                let device = inventory.select(source, id.as_deref()).ok_or_else(|| Error::Device(
                    match (source, id.is_some()) {
                        (Source::Mic, false) => "no default microphone is available",
                        (Source::System, false) => "the default output has no available monitor",
                        (_, true) => "the selected PulseAudio device is unavailable",
                    }.into()
                ))?;
                record(source, device, &tx, &stopped, &count)
            };
            if let Err(error) = run() {
                crossbeam_channel::select_biased! {
                    recv(stopped) -> _ => (),
                    send(tx, CaptureMsg::Failed { source, error: error.to_string() }) -> _ => (),
                }
            }
        })?;
        Ok(Box::new(PulseStream {
            source,
            stop: Some(stop),
            thread: Some(thread),
            dropped,
        }))
    }
}

struct PulseStream {
    source: Source,
    stop: Option<Sender<()>>,
    thread: Option<JoinHandle<()>>,
    dropped: Arc<AtomicU64>,
}

impl CaptureStream for PulseStream {
    fn source(&self) -> Source {
        self.source
    }

    fn dropped_buffers(&self) -> u64 {
        self.dropped.load(Ordering::Relaxed)
    }

    fn stop(&mut self) {
        drop(self.stop.take());
        if let Some(thread) = self.thread.take()
            && thread.join().is_err()
        {
            tracing::error!("PulseAudio capture worker panicked");
        }
    }
}

impl Drop for PulseStream {
    fn drop(&mut self) {
        self.stop();
    }
}

struct Process(Option<Child>);

impl Drop for Process {
    fn drop(&mut self) {
        let Some(mut child) = self.0.take() else {
            return;
        };
        if matches!(child.try_wait(), Ok(Some(_))) {
            return;
        }
        let _ = child.kill();
        // Reap normally without a new thread. If the kernel takes longer, keep the
        // wait off the capture worker so engine pause and shutdown can complete.
        let reap_by = Instant::now() + IO_TICK;
        while Instant::now() < reap_by {
            if matches!(child.try_wait(), Ok(Some(_))) {
                return;
            }
            thread::sleep(Duration::from_millis(2));
        }
        thread::spawn(move || {
            let _ = child.wait();
        });
    }
}

fn command(name: &str) -> Command {
    let mut command = Command::new(name);
    command.env("LC_ALL", "C").stdin(Stdio::null());
    command
}

fn start(command: &mut Command, name: &str) -> Result<Process> {
    let child = command.spawn().map_err(|error| {
        if error.kind() == io::ErrorKind::NotFound {
            Error::Device(format!(
                "{name} is missing. Install pulseaudio-utils to capture audio on Linux."
            ))
        } else {
            Error::Device(format!("could not start {name}: {error}"))
        }
    })?;
    Ok(Process(Some(child)))
}

fn socket() -> io::Result<(UnixStream, Stdio)> {
    let (reader, writer) = UnixStream::pair()?;
    reader.set_read_timeout(Some(IO_TICK))?;
    Ok((reader, Stdio::from(OwnedFd::from(writer))))
}

fn stopping(stop: &Receiver<()>) -> bool {
    stop.try_recv() != Err(TryRecvError::Empty)
}

fn temporarily_unreadable(error: &io::Error) -> bool {
    matches!(
        error.kind(),
        io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut | io::ErrorKind::Interrupted
    )
}

fn query<T: serde::de::DeserializeOwned>(args: &[&str], stop: &Receiver<()>) -> Result<T> {
    if stopping(stop) {
        return Err(Error::Device(
            "PulseAudio device discovery was cancelled".into(),
        ));
    }
    let (mut output, writer) = socket()?;
    let mut command = command("pactl");
    let mut process = start(
        command
            .args(["--format=json"])
            .args(args)
            .stdout(writer)
            .stderr(Stdio::null()),
        "pactl",
    )?;
    // Command owns the writer passed to it, so it must be dropped before reading to EOF.
    drop(command);
    let deadline = Instant::now() + QUERY_TIMEOUT;
    let mut data = Vec::new();
    let mut buffer = [0; 4096];
    let mut eof = false;
    let status: ExitStatus = loop {
        if stopping(stop) || Instant::now() >= deadline {
            return Err(Error::Device(
                "PulseAudio device discovery did not complete".into(),
            ));
        }
        if eof {
            if let Some(status) = process.0.as_mut().expect("running child").try_wait()? {
                process.0 = None;
                break status;
            }
            thread::sleep(Duration::from_millis(2));
            continue;
        }
        match output.read(&mut buffer) {
            Ok(0) => eof = true,
            Ok(n) if data.len() + n <= QUERY_LIMIT => data.extend_from_slice(&buffer[..n]),
            Ok(_) => return Err(Error::Device("PulseAudio device list is too large".into())),
            Err(error) if temporarily_unreadable(&error) => {}
            Err(error) => return Err(error.into()),
        }
    };
    if !status.success() {
        return Err(Error::Device("pactl could not query the audio server. Check that PulseAudio or PipeWire-Pulse is running.".into()));
    }
    serde_json::from_slice(&data)
        .map_err(|_| Error::Device("pactl returned invalid JSON for audio devices".into()))
}

fn record(
    source: Source,
    device: &Device,
    tx: &Sender<CaptureMsg>,
    stop: &Receiver<()>,
    dropped: &AtomicU64,
) -> Result<()> {
    if stopping(stop) {
        return Ok(());
    }
    let (mut audio, audio_writer) = socket()?;
    let (diagnostics, diagnostics_writer) = socket()?;
    diagnostics.set_nonblocking(true)?;
    let channels = if source == Source::Mic { 1 } else { 2 };
    let mut command = command("parec");
    let _process = start(
        command
            .args([
                "--raw",
                "--verbose",
                "--format=float32le",
                "--latency-msec=20",
                "--client-name=tuldMi",
            ])
            .arg(format!("--rate={RATE}"))
            .arg(format!("--channels={channels}"))
            .arg(format!("--device={}", device.stream_source))
            .arg(format!("--stream-name=tuldMi {}", source.as_str()))
            // PipeWire's linking policy can also proactively prevent moves and fallback.
            .args([
                "--property=node.dont-move=true",
                "--property=node.dont-reconnect=true",
                "--property=node.dont-fallback=true",
            ])
            .stdout(audio_writer)
            .stderr(diagnostics_writer),
        "parec",
    )?;
    drop(command);

    let deadline = Instant::now() + START_TIMEOUT;
    let mut routing = StreamRouting::default();
    let mut opened = false;
    let mut mic_liveness = None;
    let mut buffer = vec![0; RATE as usize / 100 * usize::from(channels) * 4];
    let mut filled = 0;
    while !stopping(stop) {
        let read = audio.read(&mut buffer[filled..]);
        // In verbose mode parec reports route changes on stderr. Check that stream
        // before forwarding each PCM buffer so an automatic move ends capture.
        routing.update(&diagnostics, &device.stream_source)?;
        if !opened && routing.connected {
            select! {
                recv(stop) -> _ => return Ok(()),
                send(tx, CaptureMsg::Opened {
                    source, device_id: device.info.id.clone(), device_name: device.info.name.clone(), sample_rate: RATE, channels,
                }) -> result => if result.is_err() { return Ok(()); },
            }
            opened = true;
            if source == Source::Mic {
                mic_liveness = Some(MicLiveness::new(Instant::now()));
            }
        }
        if !opened && Instant::now() >= deadline {
            return Err(Error::Device(
                "parec did not connect to the selected recording source in time".into(),
            ));
        }
        match read {
            Ok(0) => return Err(Error::Device("parec exited while capturing audio".into())),
            Ok(n) => filled += n,
            Err(error) if temporarily_unreadable(&error) => {}
            Err(error) => return Err(error.into()),
        }
        if filled == buffer.len() {
            filled = 0;
            if opened {
                if let Some(liveness) = &mut mic_liveness {
                    liveness.received(Instant::now());
                }
                let data = buffer
                    .as_chunks::<4>()
                    .0
                    .iter()
                    .copied()
                    .map(f32::from_le_bytes)
                    .collect();
                match tx.try_send(CaptureMsg::Audio {
                    source,
                    data,
                    at: Instant::now(),
                }) {
                    Ok(()) => {}
                    Err(TrySendError::Full(_)) => {
                        dropped.fetch_add(1, Ordering::Relaxed);
                    }
                    Err(TrySendError::Disconnected(_)) => return Ok(()),
                }
            }
        }
        if mic_liveness
            .as_ref()
            .is_some_and(|liveness| liveness.timed_out(Instant::now()))
        {
            return Err(Error::Device(
                "microphone stream stopped delivering audio; reconnecting".into(),
            ));
        }
    }
    Ok(())
}

struct MicLiveness {
    connected_at: Instant,
    last_buffer: Option<Instant>,
}

impl MicLiveness {
    fn new(connected_at: Instant) -> Self {
        Self { connected_at, last_buffer: None }
    }

    fn received(&mut self, at: Instant) {
        self.last_buffer = Some(at);
    }

    fn timed_out(&self, now: Instant) -> bool {
        match self.last_buffer {
            Some(last) => now.duration_since(last) >= MIC_BUFFER_GAP_TIMEOUT,
            None => now.duration_since(self.connected_at) >= MIC_FIRST_BUFFER_TIMEOUT,
        }
    }
}

#[derive(Default)]
struct StreamRouting {
    connected: bool,
    pending: Vec<u8>,
}

impl StreamRouting {
    fn update(&mut self, mut diagnostics: &UnixStream, expected: &str) -> Result<()> {
        let mut buffer = [0; 4096];
        let mut read = 0;
        loop {
            match diagnostics.read(&mut buffer) {
                Ok(0) => return Err(Error::Device("parec closed its stream diagnostics".into())),
                Ok(n) => {
                    read += n;
                    self.pending.extend_from_slice(&buffer[..n]);
                    self.check_lines(expected)?;
                    if read > 64 * 1024 || self.pending.len() > 4096 {
                        return Err(Error::Device(
                            "parec emitted excessive stream diagnostics".into(),
                        ));
                    }
                }
                Err(error) if temporarily_unreadable(&error) => break,
                Err(error) => return Err(error.into()),
            }
        }
        Ok(())
    }

    fn check_lines(&mut self, expected: &str) -> Result<()> {
        let mut complete = 0;
        for line in self
            .pending
            .split_inclusive(|b| matches!(*b, b'\r' | b'\n'))
        {
            let len = line.len();
            let ended = line.ends_with(b"\n") || line.ends_with(b"\r");
            let line = String::from_utf8_lossy(line);
            if line.contains("Stream moved to device ") {
                return Err(Error::Device(
                    "the audio server moved the stream away from the selected device".into(),
                ));
            }
            if !ended {
                break;
            }
            complete += len;
            if let Some((_, connected)) = line.split_once("Connected to device ") {
                if connected.split_once(" (index: ").map(|(name, _)| name) != Some(expected) {
                    return Err(Error::Device(
                        "parec connected to a different recording source".into(),
                    ));
                }
                self.connected = true;
            }
        }
        self.pending.drain(..complete);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn selects_only_microphones_and_verified_sink_monitors() {
        let info = serde_json::from_str(
            r#"{
            "default_sink_name": "speakers",
            "default_source_name": "speaker-monitor"
        }"#,
        )
        .unwrap();
        let sinks = serde_json::from_str(
            r#"[
            {"name": "speakers", "description": "Speakers", "monitor_source": "speaker-monitor"},
            {"name": "broken", "description": "Wrong monitor", "monitor_source": "microphone"},
            {"name": "headset", "description": "Headset", "monitor_source": "headset-monitor"}
        ]"#,
        )
        .unwrap();
        let sources = serde_json::from_str(
            r#"[
            {"name": "microphone", "monitor_source": null},
            {"name": "usb-mic", "monitor_source": ""},
            {"name": "internal-mic", "monitor_source": null},
            {"name": "speaker-monitor", "monitor_source": "speakers"},
            {"name": "headset-monitor", "monitor_source": "headset"},
            {"name": "orphan-monitor", "monitor_source": "gone"}
        ]"#,
        )
        .unwrap();
        let inventory = Inventory::from_endpoints(info, sinks, sources);

        assert_eq!(
            inventory.default_id(Source::System).as_deref(),
            Some("pulse:sink:speakers")
        );
        assert_eq!(inventory.default_id(Source::Mic), None);
        assert!(
            inventory
                .select(Source::System, Some("pulse:sink:broken"))
                .is_none()
        );
        assert!(
            inventory
                .select(Source::Mic, Some("pulse:source:usb-mic"))
                .is_some()
        );
        assert!(
            inventory
                .select(Source::Mic, Some("pulse:source:internal-mic"))
                .is_some()
        );
        assert!(
            inventory
                .select(Source::Mic, Some("pulse:source:speaker-monitor"))
                .is_none()
        );
        assert!(
            inventory
                .select(Source::Mic, Some("pulse:source:orphan-monitor"))
                .is_none()
        );
        let headset = inventory
            .select(Source::System, Some("pulse:sink:headset"))
            .unwrap();
        assert_eq!(headset.stream_source, "headset-monitor");
        assert!(!headset.info.is_default);
    }

    #[test]
    fn refuses_wrong_initial_routes_and_later_moves() {
        let mut route = StreamRouting::default();
        route
            .pending
            .extend_from_slice(b"Connected to device monitor");
        route.check_lines("monitor").unwrap();
        assert!(!route.connected);
        route
            .pending
            .extend_from_slice(b" (index: 1, suspended: no).\n");
        route.check_lines("monitor").unwrap();
        assert!(route.connected);
        route
            .pending
            .extend_from_slice(b"Stream moved to device microphone (2, not suspended).\r\n");
        assert!(route.check_lines("monitor").is_err());

        let mut route = StreamRouting::default();
        route
            .pending
            .extend_from_slice(b"Connected to device microphone (index: 2, suspended: no).\n");
        assert!(route.check_lines("monitor").is_err());
    }

    #[test]
    fn microphone_requires_first_pcm_and_continued_pcm_liveness() {
        let connected = Instant::now();
        let mut liveness = MicLiveness::new(connected);
        assert!(!liveness.timed_out(connected + MIC_FIRST_BUFFER_TIMEOUT - IO_TICK));
        assert!(liveness.timed_out(connected + MIC_FIRST_BUFFER_TIMEOUT));

        let first = connected + MIC_FIRST_BUFFER_TIMEOUT;
        liveness.received(first);
        assert!(!liveness.timed_out(first + MIC_BUFFER_GAP_TIMEOUT - IO_TICK));
        assert!(liveness.timed_out(first + MIC_BUFFER_GAP_TIMEOUT));
    }
}
