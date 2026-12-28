//! tuldMi desktop shell: owns the engine, bridges its events to the webview, and provides the
//! tray, the global pause shortcut, close-to-tray behaviour, and launch-at-login.

mod commands;
mod events;
mod phone_link;
mod updates;
#[cfg(not(target_os = "linux"))]
mod icons;
#[cfg(not(target_os = "linux"))]
mod tray;
mod window;

use std::path::PathBuf;
use std::sync::Arc;

use tauri::path::BaseDirectory;
use tauri::{AppHandle, Manager, RunEvent};
use tauri_plugin_autostart::{MacosLauncher, ManagerExt as _};
use tauri_plugin_dialog::{DialogExt, MessageDialogKind};
#[cfg(not(target_os = "linux"))]
use tauri_plugin_global_shortcut::{GlobalShortcutExt, ShortcutState};
use tuldmi_engine::engine::{Engine, EngineConfig};
use tuldmi_engine::types::CaptureState;

pub const VAD_MODEL: &str = "ggml-silero-v6.2.0.bin";
/// Bundled sound classifier for music rejection (CED-tiny, AudioSet; Apache-2.0) and its labels.
pub const SOUND_MODEL: &str = "ced-tiny-audioset.int8.onnx";
pub const SOUND_LABELS: &str = "audioset-labels.csv";

pub struct AppState {
    pub engine: Arc<Engine>,
    pub data_dir: PathBuf,
    phone_link: tokio::sync::Mutex<Option<tuldmi_phone_link::Receiver>>,
    replay_event: std::sync::Mutex<Option<uuid::Uuid>>,
    /// Keeps the non-blocking log writer alive for the process lifetime.
    _log_guard: tracing_appender::non_blocking::WorkerGuard,
}

/// A replay launch carries only a canonical event id. A malformed replay command exits in main.
pub fn replay_target<T: AsRef<std::ffi::OsStr>>(
    mut args: impl Iterator<Item = T>,
) -> Option<uuid::Uuid> {
    let arg = args.next()?;
    let raw = arg.as_ref().to_str()?;
    let id = uuid::Uuid::parse_str(raw).ok()?;
    (raw.eq_ignore_ascii_case(&id.to_string()) && args.next().is_none()).then_some(id)
}

fn replay_launch() -> Option<uuid::Uuid> {
    let mut args = std::env::args_os().skip(1);
    (args.next()?.as_os_str() == "--replay-event")
        .then(|| replay_target(args))
        .flatten()
}

pub fn run() {
    let builder = tauri::Builder::default()
        .plugin(tauri_plugin_single_instance::init(|app, args, _cwd| {
            if args.get(1).is_some_and(|arg| arg == "--replay-event") {
                if let Some(id) = replay_target(args.iter().skip(2))
                    && let Some(state) = app.try_state::<AppState>()
                    && state.engine.settings().replay_with_rsrewind
                {
                    use tauri::Emitter;
                    if let Ok(mut target) = state.replay_event.lock() {
                        *target = Some(id);
                    }
                    window::show_main(app);
                    let _ = app.emit_to("main", "replay-event-pending", ());
                }
            } else if args.iter().any(|a| a == PAUSE_ARG) {
                let ack = args
                    .iter()
                    .position(|a| a == PAUSE_ACK_ARG)
                    .and_then(|i| args.get(i + 1))
                    .and_then(|t| uuid::Uuid::parse_str(t).ok());
                pause_by_request(app, ack);
            } else {
                window::show_main(app);
            }
        }))
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_autostart::init(
            MacosLauncher::LaunchAgent,
            if cfg!(target_os = "linux") {
                None
            } else {
                Some(vec!["--minimized"])
            },
        ));
    // The Linux webview handles pause while focused. Do not require an X11
    // global shortcut manager to initialize on a Wayland desktop.
    #[cfg(not(target_os = "linux"))]
    let builder = builder.plugin(
        tauri_plugin_global_shortcut::Builder::new()
            .with_handler(|app, _shortcut, event| {
                if event.state == ShortcutState::Pressed {
                    toggle_pause(app);
                }
            })
            .build(),
    );
    let app = builder
        .setup(|app| {
            if let Err(e) = setup(app.handle()) {
                // Never leave capture running without a visible tray/window: stop the engine
                // first, then report without blocking the main thread, then exit.
                if let Some(state) = app.try_state::<AppState>() {
                    state.engine.shutdown();
                }
                tracing::error!(error = %e, "startup failed");
                let msg = format!("tuldMi could not start.\n\n{e}");
                app.dialog()
                    .message(msg)
                    .title("tuldMi")
                    .kind(MessageDialogKind::Error)
                    .show(|_| std::process::exit(1));
            }
            Ok(())
        })
        .on_window_event(window::on_event)
        .invoke_handler(tauri::generate_handler![
            commands::get_status,
            updates::open_update_guide,
            commands::take_replay_event,
            commands::show_in_rsrewind,
            commands::rsrewind_available,
            phone_link::start_phone_link,
            phone_link::phone_link_status,
            phone_link::cancel_phone_link,
            phone_link::previous_phone_library_available,
            phone_link::import_previous_phone_library,
            commands::set_paused,
            commands::set_monitoring,
            commands::list_devices,
            commands::get_settings,
            commands::begin_remote_sign_in,
            commands::poll_remote_sign_in,
            commands::library_clips,
            commands::library_audio,
            commands::library_delete,
            commands::has_transcription_api_key,
            commands::set_transcription_api_key,
            commands::delete_transcription_api_key,
            commands::update_settings,
            commands::list_events,
            commands::get_event,
            commands::playback_audio,
            commands::search,
            commands::retry_event,
            commands::delete_event,
            commands::delete_event_audio,
            commands::delete_all_history,
            commands::list_models,
            commands::download_model,
            commands::cancel_model_download,
            commands::delete_model,
            commands::storage_stats,
            commands::open_data_dir,
            commands::mcp_server_path,
            commands::speaker_models,
            commands::rename_speaker,
            commands::separate_past_recordings,
            commands::transcribe_anyway,
            commands::export_transcripts,
            commands::reveal_path,
            commands::quit_app,
        ])
        .build(tauri::generate_context!())
        .unwrap_or_else(|e| {
            eprintln!("tuldMi failed to build: {e}");
            std::process::exit(1);
        });

    app.run(|app, event| match event {
        // A tray can keep the app running after its last window disappears.
        // Linux always exits here, even if the window was destroyed unexpectedly.
        #[cfg(not(target_os = "linux"))]
        RunEvent::ExitRequested { code: None, api, .. } => api.prevent_exit(),
        // Flush in-progress speech while the event loop is still alive.
        RunEvent::ExitRequested { .. } => shutdown(app),
        // Fallback for exits that skip ExitRequested (e.g. Windows logoff, macOS log out).
        // Idempotent.
        RunEvent::Exit => shutdown(app),
        // Dock icon clicked while the window is hidden to the menu bar.
        #[cfg(target_os = "macos")]
        RunEvent::Reopen { .. } => window::show_main(app),
        _ => {}
    });
}

static EXITING: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

pub fn is_exiting() -> bool {
    EXITING.load(std::sync::atomic::Ordering::Acquire)
}

/// `tuldmi --pause` (what `tuldmi mcp`'s `pause_recording` runs): a running tuldMi gets the
/// argument through the single-instance plugin and pauses; that process then exits 0.
pub const PAUSE_ARG: &str = "--pause";
/// Exit code of `tuldmi --pause` when no tuldMi was running: nothing is started.
pub const PAUSE_NOT_RUNNING: i32 = 3;
/// `--pause-ack <uuid>`: when the request has been handled, the running app writes the outcome
/// to `<data dir>/mcp/<uuid>` (`paused`, `not-recording`, `not-set-up`, `starting`, `failed`).
/// The plugin's own exit code only says the request was handed over, not that it worked.
pub const PAUSE_ACK_ARG: &str = "--pause-ack";

fn write_pause_ack(app: &AppHandle, token: Option<uuid::Uuid>, outcome: &str) {
    let Some(token) = token else { return };
    let Ok(dir) = app.path().app_data_dir().map(|d| d.join("mcp")) else {
        return;
    };
    // Written whole, then renamed, so the reader never sees a partial outcome.
    let partial = dir.join(format!("{token}.partial"));
    let result = std::fs::create_dir_all(&dir)
        .and_then(|()| std::fs::write(&partial, outcome))
        .and_then(|()| std::fs::rename(&partial, dir.join(token.to_string())));
    if let Err(e) = result {
        tracing::warn!(error = %e, "pause acknowledgement not written");
    }
}

/// Pause, never resume, at another process's request (`tuldmi --pause`). The same path as the
/// tray, so the icon shows it. Already paused (or not set up yet) stays as it is.
fn pause_by_request(app: &AppHandle, ack: Option<uuid::Uuid>) {
    let Some(state) = app.try_state::<AppState>() else {
        write_pause_ack(app, ack, "starting");
        return;
    };
    let engine = state.engine.clone();
    let handle = app.clone();
    let spawned = std::thread::Builder::new()
        .name("tuldmi-pause-request".into())
        .spawn(move || {
            let _serial = TOGGLE.lock();
            let outcome = if !engine.settings().onboarding_complete {
                "not-set-up"
            } else if matches!(
                engine.status().state,
                CaptureState::Recording | CaptureState::Starting | CaptureState::Error
            ) {
                tracing::info!("pausing at the request of another program (tuldmi --pause)");
                match engine.set_paused(true) {
                    Ok(status) if status.state == CaptureState::Paused => "paused",
                    Ok(_) => "failed",
                    Err(e) => {
                        tracing::warn!(error = %e, "pause request failed");
                        "failed"
                    }
                }
            } else {
                "not-recording"
            };
            write_pause_ack(&handle, ack, outcome);
        });
    if let Err(e) = spawned {
        tracing::warn!(error = %e, "pause request thread failed to start");
        write_pause_ack(app, ack, "failed");
    }
}

/// Serializes pause/resume requests (tray, shortcut, `--pause`).
static TOGGLE: parking_lot::Mutex<()> = parking_lot::Mutex::new(());

fn setup(app: &AppHandle) -> Result<(), String> {
    // We are the only instance, so nothing is running to pause: say so and start nothing.
    if std::env::args().any(|a| a == PAUSE_ARG) {
        std::process::exit(PAUSE_NOT_RUNNING);
    }
    let replay = replay_launch();
    if replay.is_some() {
        let allowed = app
            .path()
            .app_data_dir()
            .ok()
            .and_then(|dir| tuldmi_engine::storage::Store::open_read_only(&dir).ok())
            .and_then(|store| store.load_settings().ok())
            .is_some_and(|settings| settings.replay_with_rsrewind);
        if !allowed {
            std::process::exit(2);
        }
    }
    // The main window is configured with `create: false` and built here, after the `--pause`
    // exit above, so asking a tuldMi that isn't running to pause never starts a WebView.
    let mut config = app
        .config()
        .app
        .windows
        .iter()
        .find(|w| w.label == "main")
        .cloned()
        .ok_or("main window missing from tauri.conf.json")?;
    // Some Linux desktops have no tray host. Always create a visible control
    // surface before starting capture, including old --minimized login entries.
    if cfg!(target_os = "linux") {
        config.visible = true;
    }
    tauri::WebviewWindowBuilder::from_config(app, &config)
        .and_then(|w| w.build())
        .map_err(|e| e.to_string())?;
    let data_dir = app.path().app_data_dir().map_err(|e| e.to_string())?;
    std::fs::create_dir_all(&data_dir)
        .map_err(|e| format!("cannot create {}: {e}", data_dir.display()))?;

    let log_dir = data_dir.join("logs");
    let appender = tracing_appender::rolling::daily(&log_dir, "tuldmi.log");
    let (writer, guard) = tracing_appender::non_blocking(appender);
    let filter =
        tracing_subscriber::EnvFilter::try_from_env("TULDMI_LOG").unwrap_or_else(|_| "info".into());
    let _ = tracing_subscriber::fmt()
        .with_env_filter(filter)
        .with_writer(writer)
        .with_ansi(false)
        .try_init();
    tracing::info!(version = env!("CARGO_PKG_VERSION"), "tuldMi starting");

    let vad_model_path = app
        .path()
        .resolve(VAD_MODEL, BaseDirectory::Resource)
        .ok()
        .filter(|p| p.exists());
    let resource = |name: &str| {
        app.path()
            .resolve(name, BaseDirectory::Resource)
            .ok()
            .filter(|p| p.exists())
    };
    let sound_model = resource(SOUND_MODEL).zip(resource(SOUND_LABELS));
    if sound_model.is_none() {
        tracing::warn!("bundled sound classifier not found; music is transcribed like speech");
    }
    if vad_model_path.is_none() {
        tracing::warn!("bundled Silero VAD model not found; using energy VAD");
    }
    #[cfg(not(target_os = "linux"))]
    tray::create(app).map_err(|e| e.to_string())?;
    #[cfg(target_os = "macos")]
    mac_menu(app).map_err(|e| e.to_string())?;

    let sink = Arc::new(events::TauriSink::new(app.clone()));
    let engine = Engine::start(
        EngineConfig {
            data_dir: data_dir.clone(),
            vad_model_path,
            suppress_autostart: replay.is_some(),
            speaker_worker: commands::sidecar("tuldmi-speakers"),
            sound_model,
        },
        sink,
    )
    .map_err(|e| e.to_string())?;
    let engine = Arc::new(engine);
    let settings = engine.settings();
    app.manage(AppState {
        engine: engine.clone(),
        data_dir,
        phone_link: tokio::sync::Mutex::new(None),
        replay_event: std::sync::Mutex::new(replay),
        _log_guard: guard,
    });

    events::update_indicator(app, &engine.status());

    #[cfg(not(target_os = "linux"))]
    if let Err(e) = register_shortcut(app, None, &settings.pause_shortcut) {
        tracing::warn!(error = %e, "pause shortcut not registered");
    }
    if replay.is_none()
        && let Err(e) = sync_autostart(app, settings.launch_at_login)
    {
        tracing::warn!(error = %e, "launch-at-login not applied");
    }

    let minimized = std::env::args().any(|a| a == "--minimized");
    if cfg!(target_os = "linux") || !minimized || !settings.onboarding_complete {
        window::show_main(app);
    }
    // macOS CI waits for this line: setup got all the way through.
    tracing::info!("tuldMi ready");
    Ok(())
}

/// The macOS app menu. Its Quit goes through `app.exit(0)` like the tray's, so Cmd+Q takes the
/// `ExitRequested` path that flushes in-progress speech (the default menu's Quit would only reach
/// the `RunEvent::Exit` fallback). The Edit menu is what makes Cmd+C/V/A work in the webview.
#[cfg(target_os = "macos")]
fn mac_menu(app: &AppHandle) -> tauri::Result<()> {
    use tauri::menu::{Menu, MenuItemBuilder, SubmenuBuilder};
    let settings = MenuItemBuilder::with_id("app-settings", "Settings…")
        .accelerator("Cmd+,")
        .build(app)?;
    let quit = MenuItemBuilder::with_id("app-quit", "Quit tuldMi")
        .accelerator("Cmd+Q")
        .build(app)?;
    let app_menu = SubmenuBuilder::new(app, "tuldMi")
        .about(None)
        .separator()
        .item(&settings)
        .separator()
        .services()
        .separator()
        .hide()
        .hide_others()
        .show_all()
        .separator()
        .item(&quit)
        .build()?;
    let edit = SubmenuBuilder::new(app, "Edit")
        .undo()
        .redo()
        .separator()
        .cut()
        .copy()
        .paste()
        .select_all()
        .build()?;
    let window = SubmenuBuilder::new(app, "Window")
        .minimize()
        .separator()
        .close_window()
        .build()?;
    app.set_menu(Menu::with_items(app, &[&app_menu, &edit, &window])?)?;
    app.on_menu_event(|app, event| match event.id().as_ref() {
        "app-quit" => app.exit(0),
        "app-settings" => {
            window::show_main(app);
            let _ = tauri::Emitter::emit(
                app,
                events::NAVIGATE,
                events::Navigate {
                    view: "settings",
                    section: None,
                },
            );
        }
        _ => {}
    });
    Ok(())
}

pub fn engine(app: &AppHandle) -> Arc<Engine> {
    app.state::<AppState>().engine.clone()
}

/// Global shortcut / tray action. Before onboarding is done there is nothing to pause, so it
/// just brings the window forward.
#[cfg(not(target_os = "linux"))]
pub fn toggle_pause(app: &AppHandle) {
    let Some(state) = app.try_state::<AppState>() else {
        return;
    };
    let engine = state.engine.clone();
    if !engine.settings().onboarding_complete {
        window::show_main(app);
        return;
    }
    // Tray and global-shortcut handlers run on the main thread; `set_paused` waits for the
    // engine to flush, which may itself need the main thread. Never wait here. Toggles are
    // serialized and each reads the state only once the previous one finished, so two quick
    // presses mean pause-then-resume rather than two pauses.
    let spawned = std::thread::Builder::new()
        .name("tuldmi-toggle".into())
        .spawn(move || {
            let _serial = TOGGLE.lock();
            let recording = matches!(
                engine.status().state,
                CaptureState::Recording | CaptureState::Starting | CaptureState::Error
            );
            if let Err(e) = engine.set_paused(recording) {
                tracing::warn!(error = %e, "toggle pause failed");
            }
        });
    if let Err(e) = spawned {
        tracing::warn!(error = %e, "toggle pause thread failed to start");
    }
}

#[cfg(not(target_os = "linux"))]
pub fn register_shortcut(app: &AppHandle, old: Option<&str>, new: &str) -> Result<(), String> {
    let gs = app.global_shortcut();
    if let Some(old) = old.filter(|o| !o.is_empty()) {
        let _ = gs.unregister(old);
    }
    if new.trim().is_empty() {
        return Ok(());
    }
    gs.register(new)
        .map_err(|e| format!("Could not register shortcut {new}: {e}"))
}

pub fn sync_autostart(app: &AppHandle, enabled: bool) -> Result<(), String> {
    let al = app.autolaunch();
    let current = al.is_enabled().unwrap_or(false);
    match (enabled, current) {
        (true, false) => al.enable(),
        (false, true) => al.disable(),
        _ => Ok(()),
    }
    .map_err(|e| format!("Could not change launch at login: {e}"))
}

fn shutdown(app: &AppHandle) {
    EXITING.store(true, std::sync::atomic::Ordering::Release);
    if let Some(state) = app.try_state::<AppState>() {
        state.engine.shutdown();
    }
    tracing::info!("tuldMi stopped");
}
