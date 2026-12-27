// No console window in release builds on Windows. MCP inherits its client's pipes.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod mcp;

fn main() -> std::process::ExitCode {
    // The stdio server must never enter Tauri, even on a malformed MCP command.
    // The desktop and --pause still use the same single-instance plugin.
    let mut args = std::env::args_os().skip(1);
    if args.next().as_deref() == Some(std::ffi::OsStr::new("mcp")) {
        return mcp::run(args);
    }
    tuldmi_lib::run();
    std::process::ExitCode::SUCCESS
}
