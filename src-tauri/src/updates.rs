//! User-assisted update discovery. Only the fixed desktop download guide can be opened.

use tauri::AppHandle;
use tauri_plugin_opener::OpenerExt;

const DESKTOP_GUIDE: &str = "https://spillerstech.us/tuldMi/#download";

#[tauri::command]
pub(crate) fn open_update_guide(app: AppHandle) -> Result<(), String> {
    app.opener()
        .open_url(DESKTOP_GUIDE, None::<&str>)
        .map_err(|error| error.to_string())
}
