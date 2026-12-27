use std::net::{IpAddr, Ipv4Addr, UdpSocket};

use tauri::State;
use tuldmi_engine::engine::{LegacyVisitReceipt, PhoneClip};
use tuldmi_phone_link::{Receipt, Receiver, Status};

use crate::AppState;

#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Pairing {
    host: Ipv4Addr,
    qr_svg: String,
}

fn local_address() -> Option<Ipv4Addr> {
    let route = UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0)).ok()?;
    // Ask the OS which interface carries the default route. No datagram is sent.
    route.connect((Ipv4Addr::new(192, 0, 2, 1), 9)).ok()?;
    match route.local_addr().ok()?.ip() {
        IpAddr::V4(ip) if ip.is_private() => Some(ip),
        _ => None,
    }
}

#[tauri::command]
pub async fn start_phone_link(
    address: Option<String>,
    state: State<'_, AppState>,
) -> Result<Pairing, String> {
    let mut active = state.phone_link.lock().await;
    if let Some(active) = active.as_mut() {
        active.cancel()?;
    }
    let host = match address.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        Some(address) => address.parse::<Ipv4Addr>().ok().filter(Ipv4Addr::is_private),
        None => local_address(),
    }
    .ok_or("Enter this desktop’s private Wi-Fi or Ethernet IPv4 address.")?;
    let engine = state.engine.clone();
    let receiver = Receiver::start(host, move |visit| {
        let mixed = visit.is_mixed();
        let clips = visit.clips.into_iter().map(|clip| PhoneClip {
            offset_ms: clip.offset_ms,
            duration_ms: clip.duration_ms,
            opus: clip.opus,
            transcript: clip.transcript,
        }).collect();
        let receipt = engine.import_phone_conversation(visit.id, visit.started_at_ms, visit.ended_at_ms, mixed, clips)
            .map_err(|_| "Couldn’t import the visit. Check available storage and try again.")?;
        Ok(Receipt { clips: receipt.clips, already_received: receipt.already_received })
    }).await?;
    let pairing = Pairing { host, qr_svg: receiver.qr_svg().into() };
    *active = Some(receiver);
    Ok(pairing)
}

#[tauri::command]
pub async fn phone_link_status(state: State<'_, AppState>) -> Result<Option<Status>, String> {
    Ok(state.phone_link.lock().await.as_ref().map(Receiver::status))
}

#[tauri::command]
pub async fn cancel_phone_link(state: State<'_, AppState>) -> Result<(), String> {
    let mut active = state.phone_link.lock().await;
    if let Some(receiver) = active.as_mut() {
        receiver.cancel()?;
    }
    *active = None;
    Ok(())
}

fn previous_library(state: &AppState) -> Option<std::path::PathBuf> {
    let path = state.data_dir.parent()?.join("com.spillerstech.tuldmi.phonelink");
    (path != state.data_dir && path.join("tuldmi.db").is_file()).then_some(path)
}

#[tauri::command]
pub fn previous_phone_library_available(state: State<'_, AppState>) -> bool {
    previous_library(&state).is_some()
}

#[tauri::command]
pub async fn import_previous_phone_library(state: State<'_, AppState>) -> Result<LegacyVisitReceipt, String> {
    let path = previous_library(&state).ok_or("No previous Phone Link library was found.")?;
    let engine = state.engine.clone();
    tauri::async_runtime::spawn_blocking(move || engine.import_previous_phone_library(&path))
        .await.map_err(|_| "The import stopped.")?
        .map_err(|_| "Couldn’t open the previous library. Check that this desktop can unlock it.".into())
}
