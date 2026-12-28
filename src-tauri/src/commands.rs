//! Tauri commands. Every command is `async` so it runs off the main (UI) thread; errors are
//! user-presentable strings. Contract: `docs/IPC.md`.

use std::path::PathBuf;

use tauri::{AppHandle, Manager, State};
use tauri_plugin_opener::OpenerExt;
use tuldmi_engine::engine::ExportFormat;
use tuldmi_engine::types::*;
use uuid::Uuid;

use crate::AppState;

type Res<T> = Result<T, String>;

fn err(e: impl std::fmt::Display) -> String {
    e.to_string()
}

fn id(s: &str) -> Res<Uuid> {
    Uuid::parse_str(s).map_err(|_| "Unknown item.".to_string())
}

#[tauri::command]
pub async fn take_replay_event(state: State<'_, AppState>) -> Res<Option<Uuid>> {
    let mut pending = state
        .replay_event
        .lock()
        .map_err(|_| "Replay navigation unavailable")?;
    let event = pending.take();
    Ok(event.filter(|_| state.engine.settings().replay_with_rsrewind))
}

fn rsrewind_executable() -> Option<PathBuf> {
    if !cfg!(target_os = "macos") {
        return None;
    }
    const MARKER: &[u8] = b"rsRewind local-replay-v1\n";
    let mut roots = vec![PathBuf::from("/Applications")];
    if let Some(home) = std::env::var_os("HOME") {
        let home = PathBuf::from(home);
        if home.is_absolute() {
            roots.push(home.join("Applications"));
        }
    }
    roots.into_iter().find_map(|root| {
        let bundle = root.join("rsRewind.app");
        let marker = bundle.join("Contents/Resources/replay-v1.marker");
        let exe = bundle.join("Contents/MacOS/rsrewind");
        let marker_meta = marker.symlink_metadata().ok()?;
        if !marker_meta.is_file()
            || marker_meta.len() != MARKER.len() as u64
            || marker.canonicalize().ok()? != marker
            || std::fs::read(&marker).ok().as_deref() != Some(MARKER)
            || exe.canonicalize().ok()? != exe
            || !exe.symlink_metadata().ok()?.is_file()
        {
            return None;
        }
        Some(exe)
    })
}

#[tauri::command]
pub async fn rsrewind_available(state: State<'_, AppState>) -> Res<bool> {
    Ok(state.engine.settings().replay_with_rsrewind && rsrewind_executable().is_some())
}

#[tauri::command]
pub async fn show_in_rsrewind(
    state: State<'_, AppState>,
    event_id: Uuid,
    segment_id: Option<Uuid>,
) -> Res<()> {
    if !state.engine.settings().replay_with_rsrewind {
        return Err("Enable local replay in Privacy & data first.".into());
    }
    let executable = rsrewind_executable().ok_or("A compatible rsRewind is unavailable.")?;
    let event = state
        .engine
        .store()
        .get_event(event_id)
        .map_err(err)?
        .ok_or("This event is no longer available.")?;
    let time = match segment_id {
        Some(id) => event
            .segments
            .iter()
            .find(|segment| segment.id == id)
            .and_then(|segment| event.started_at.checked_add(segment.start_ms))
            .ok_or("This turn is no longer available.")?,
        None => event.started_at,
    };
    tauri::async_runtime::spawn_blocking(move || open_rsrewind(executable, Some(time)))
        .await
        .map_err(|_| "Could not open rsRewind.".to_owned())?
}

#[cfg(not(target_os = "linux"))]
pub(crate) fn open_preferred_history(app: &AppHandle) {
    let settings = app
        .try_state::<AppState>()
        .map(|state| state.engine.settings());
    if settings
        .is_some_and(|settings| settings.replay_with_rsrewind && settings.prefer_rsrewind_history)
        && let Some(executable) = rsrewind_executable()
    {
        let app = app.clone();
        tauri::async_runtime::spawn_blocking(move || {
            if open_rsrewind(executable, None).is_err() {
                let window_app = app.clone();
                let _ = app.run_on_main_thread(move || show_own_history(&window_app));
            }
        });
    } else {
        show_own_history(app);
    }
}

#[cfg(not(target_os = "linux"))]
fn show_own_history(app: &AppHandle) {
    use tauri::Emitter;
    crate::window::show_main(app);
    let _ = app.emit(
        crate::events::NAVIGATE,
        crate::events::Navigate {
            view: "timeline",
            section: None,
        },
    );
}

fn open_rsrewind(executable: PathBuf, time: Option<i64>) -> Res<()> {
    let mut command = std::process::Command::new(executable);
    command.arg("ui");
    if let Some(time) = time {
        command.args(["--at-ms", &time.to_string()]);
    }
    command
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status()
        .map_err(|_| "Could not open rsRewind.".to_owned())?
        .success()
        .then_some(())
        .ok_or_else(|| "rsRewind could not open this time.".to_owned())
}

#[tauri::command]
pub async fn get_status(state: State<'_, AppState>) -> Res<CaptureStatus> {
    Ok(state.engine.status())
}

#[tauri::command]
pub async fn set_paused(state: State<'_, AppState>, paused: bool) -> Res<CaptureStatus> {
    state.engine.set_paused(paused).map_err(err)
}

#[tauri::command]
pub async fn set_monitoring(state: State<'_, AppState>, enabled: bool) -> Res<CaptureStatus> {
    state.engine.set_monitoring(enabled).map_err(err)
}

#[tauri::command]
pub async fn list_devices(state: State<'_, AppState>) -> Res<Vec<DeviceInfo>> {
    state.engine.list_devices().map_err(err)
}

#[tauri::command]
pub async fn get_settings(state: State<'_, AppState>) -> Res<Settings> {
    Ok(state.engine.settings())
}

#[tauri::command]
pub async fn begin_remote_sign_in(
    app: AppHandle,
    state: State<'_, AppState>,
) -> Res<tuldmi_engine::transcribe::remote::DeviceLogin> {
    let engine = state.engine.clone();
    let login = tauri::async_runtime::spawn_blocking(move || engine.begin_remote_sign_in())
        .await
        .map_err(err)?
        .map_err(err)?;
    // The engine checks that this URL belongs to the configured HTTPS issuer.
    app.opener()
        .open_url(&login.verification_uri, None::<&str>)
        .map_err(err)?;
    Ok(login)
}

#[tauri::command]
pub async fn poll_remote_sign_in(state: State<'_, AppState>) -> Res<bool> {
    let engine = state.engine.clone();
    tauri::async_runtime::spawn_blocking(move || engine.poll_remote_sign_in())
        .await
        .map_err(err)?
        .map_err(err)
}

#[tauri::command]
pub async fn library_clips(
    state: State<'_, AppState>,
    query: String,
    before: Option<i64>,
    before_id: Option<Uuid>,
) -> Res<tuldmi_engine::transcribe::remote::LibraryPage> {
    let engine = state.engine.clone();
    tauri::async_runtime::spawn_blocking(move || {
        engine
            .library_provider()?
            .list_clips(&query, before, before_id)
    })
    .await
    .map_err(err)?
    .map_err(err)
}

#[tauri::command]
pub async fn library_audio(state: State<'_, AppState>, id: Uuid) -> Res<tauri::ipc::Response> {
    let engine = state.engine.clone();
    tauri::async_runtime::spawn_blocking(move || engine.library_provider()?.clip_audio(id))
        .await
        .map_err(err)?
        .map(tauri::ipc::Response::new)
        .map_err(err)
}

#[tauri::command]
pub async fn library_delete(state: State<'_, AppState>, id: Uuid) -> Res<()> {
    let engine = state.engine.clone();
    tauri::async_runtime::spawn_blocking(move || engine.library_provider()?.delete_clip(id))
        .await
        .map_err(err)?
        .map_err(err)
}

#[tauri::command]
pub async fn has_transcription_api_key(state: State<'_, AppState>) -> Res<bool> {
    let engine = state.engine.clone();
    tauri::async_runtime::spawn_blocking(move || engine.has_transcription_api_key())
        .await
        .map_err(err)?
        .map_err(err)
}
#[tauri::command]
pub async fn set_transcription_api_key(state: State<'_, AppState>, key: String) -> Res<()> {
    let engine = state.engine.clone();
    tauri::async_runtime::spawn_blocking(move || engine.set_transcription_api_key(&key))
        .await
        .map_err(err)?
        .map_err(err)
}
#[tauri::command]
pub async fn delete_transcription_api_key(state: State<'_, AppState>) -> Res<()> {
    let engine = state.engine.clone();
    tauri::async_runtime::spawn_blocking(move || engine.delete_transcription_api_key())
        .await
        .map_err(err)?
        .map_err(err)
}

#[tauri::command]
pub async fn update_settings(
    app: AppHandle,
    state: State<'_, AppState>,
    settings: Settings,
) -> Res<Settings> {
    let old = state.engine.settings();
    let saved = state.engine.update_settings(settings).map_err(err)?;
    if old.launch_at_login != saved.launch_at_login
        && let Err(e) = crate::sync_autostart(&app, saved.launch_at_login)
    {
        // Don't let the setting claim something the desktop didn't do.
        let mut reverted = saved.clone();
        reverted.launch_at_login = old.launch_at_login;
        let _ = state.engine.update_settings(reverted);
        return Err(e);
    }
    #[cfg(not(target_os = "linux"))]
    if old.pause_shortcut != saved.pause_shortcut
        && let Err(e) =
            crate::register_shortcut(&app, Some(&old.pause_shortcut), &saved.pause_shortcut)
    {
        // Restore the previous working shortcut so the user isn't left without one.
        let _ = crate::register_shortcut(&app, None, &old.pause_shortcut);
        let mut reverted = saved.clone();
        reverted.pause_shortcut = old.pause_shortcut.clone();
        let _ = state.engine.update_settings(reverted);
        return Err(e);
    }
    Ok(saved)
}

#[tauri::command]
pub async fn list_events(
    state: State<'_, AppState>,
    before: Option<i64>,
    before_id: Option<String>,
    limit: u32,
) -> Res<Vec<SpeechEvent>> {
    let cursor = match (before, before_id) {
        (Some(at), Some(id)) => Some((at, self::id(&id)?)),
        // A timestamp alone means "older than this instant"; the nil UUID sorts first, so
        // every event at exactly `at` is excluded and nothing before it is skipped.
        (Some(at), None) => Some((at, Uuid::nil())),
        _ => None,
    };
    state
        .engine
        .store()
        .list_events_page(cursor, limit.clamp(1, 500))
        .map_err(err)
}

#[tauri::command]
pub async fn get_event(state: State<'_, AppState>, id: String) -> Res<Option<SpeechEvent>> {
    state.engine.store().get_event(self::id(&id)?).map_err(err)
}

#[tauri::command]
pub async fn playback_audio(state: State<'_, AppState>, id: Uuid) -> Res<tauri::ipc::Response> {
    let engine = state.engine.clone();
    tauri::async_runtime::spawn_blocking(move || engine.playback_audio(id))
        .await
        .map_err(err)?
        .map(tauri::ipc::Response::new)
        .map_err(err)
}

#[tauri::command]
pub async fn search(state: State<'_, AppState>, query: SearchQuery) -> Res<Vec<SearchHit>> {
    state.engine.search(&query).map_err(err)
}

#[tauri::command]
pub async fn retry_event(state: State<'_, AppState>, id: String) -> Res<bool> {
    state.engine.retry_event(self::id(&id)?).map_err(err)
}

#[tauri::command]
pub async fn delete_event(state: State<'_, AppState>, id: String) -> Res<()> {
    state.engine.delete_event(self::id(&id)?).map_err(err)
}

#[tauri::command]
pub async fn delete_event_audio(state: State<'_, AppState>, id: String) -> Res<()> {
    state.engine.delete_event_audio(self::id(&id)?).map_err(err)
}

#[tauri::command]
pub async fn delete_all_history(state: State<'_, AppState>) -> Res<()> {
    state.engine.delete_all_history().map_err(err)
}

#[tauri::command]
pub async fn list_models(state: State<'_, AppState>) -> Res<Vec<ModelInfo>> {
    state.engine.list_models().map_err(err)
}

#[tauri::command]
pub async fn download_model(state: State<'_, AppState>, model_id: String) -> Res<()> {
    state.engine.download_model(&model_id).map_err(err)
}

#[tauri::command]
pub async fn cancel_model_download(state: State<'_, AppState>, model_id: String) -> Res<()> {
    state.engine.cancel_model_download(&model_id);
    Ok(())
}

#[tauri::command]
pub async fn delete_model(state: State<'_, AppState>, model_id: String) -> Res<()> {
    state.engine.delete_model(&model_id).map_err(err)
}

#[tauri::command]
pub async fn storage_stats(state: State<'_, AppState>) -> Res<StorageStats> {
    state.engine.storage_stats().map_err(err)
}

#[tauri::command]
pub async fn open_data_dir(app: AppHandle, state: State<'_, AppState>) -> Res<()> {
    app.opener()
        .open_path(state.data_dir.to_string_lossy(), None::<&str>)
        .map_err(err)
}

/// An executable installed next to the app (Tauri `externalBin`), if present.
pub fn sidecar(name: &str) -> Option<std::path::PathBuf> {
    let exe = std::env::current_exe().ok()?;
    exe.parent()
        .map(|dir| dir.join(format!("{name}{}", std::env::consts::EXE_SUFFIX)))
        .filter(|p| p.is_file())
}

/// The executable for the assistant client. Pass `mcp` as a separate argument.
#[tauri::command]
pub async fn mcp_server_path() -> Res<Option<String>> {
    Ok(std::env::current_exe().ok().and_then(|p| p.into_os_string().into_string().ok()))
}

#[tauri::command]
pub async fn speaker_models(state: State<'_, AppState>) -> Res<Vec<ModelInfo>> {
    state.engine.speaker_models().map_err(err)
}

#[tauri::command]
pub async fn rename_speaker(state: State<'_, AppState>, id: String, label: String) -> Res<()> {
    let id = uuid::Uuid::parse_str(&id).map_err(err)?;
    state.engine.rename_speaker(id, &label).map_err(err)
}

/// "Transcribe anyway" on an event judged music; false if it can't be.
#[tauri::command]
pub async fn transcribe_anyway(state: State<'_, AppState>, id: String) -> Res<bool> {
    let id = uuid::Uuid::parse_str(&id).map_err(err)?;
    state.engine.transcribe_anyway(id).map_err(err)
}

/// Starts "Separate past recordings"; returns how many events it will look at.
#[tauri::command]
pub async fn separate_past_recordings(state: State<'_, AppState>) -> Res<u32> {
    state.engine.separate_past_recordings().map_err(err)
}

#[tauri::command]
pub async fn export_transcripts(
    app: AppHandle,
    state: State<'_, AppState>,
    format: String,
    from: Option<i64>,
    to: Option<i64>,
) -> Res<String> {
    let format = match format.as_str() {
        "markdown" => ExportFormat::Markdown,
        "json" => ExportFormat::Json,
        _ => return Err("Unknown export format.".into()),
    };
    let docs = app.path().document_dir().map_err(err)?;
    let path = state
        .engine
        .export(format, from, to, &docs.join("tuldMi Exports"))
        .map_err(err)?;
    Ok(path.to_string_lossy().into_owned())
}

/// Only paths inside the data dir or the exports folder may be revealed.
#[tauri::command]
pub async fn reveal_path(app: AppHandle, state: State<'_, AppState>, path: String) -> Res<()> {
    let p = PathBuf::from(&path);
    let exports = app
        .path()
        .document_dir()
        .map_err(err)?
        .join("tuldMi Exports");
    let canon = p
        .canonicalize()
        .map_err(|_| "That file no longer exists.".to_string())?;
    let allowed = [state.data_dir.clone(), exports]
        .iter()
        .filter_map(|d| d.canonicalize().ok())
        .any(|d| canon.starts_with(d));
    if !allowed {
        return Err("Not allowed.".into());
    }
    app.opener().reveal_item_in_dir(canon).map_err(err)
}

#[tauri::command]
pub async fn quit_app(app: AppHandle) -> Res<()> {
    app.exit(0);
    Ok(())
}
