#[cfg(target_os = "android")]
mod speech;
#[cfg(target_os = "android")]
mod phone_transfer;
use tauri::{WebviewUrl, WebviewWindowBuilder};

#[tauri::mobile_entry_point]
pub fn run() {
    tauri::Builder::default()
        .setup(|app| {
            WebviewWindowBuilder::new(app, "main", WebviewUrl::default())
                .use_https_scheme(true)
                .on_navigation(|url| {
                    url.scheme() == "https"
                        && url.host_str() == Some("tauri.localhost")
                        && url.port().is_none()
                        && matches!(url.path(), "/" | "/index.html")
                })
                .build()?;
            Ok(())
        })
        .run(tauri::generate_context!())
        .expect("mobile shell startup failed");
}
