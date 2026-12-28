// No console window in release builds on Windows. MCP inherits its client's pipes.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod mcp;
mod replay;

fn main() -> std::process::ExitCode {
    // The stdio server must never enter Tauri, even on a malformed MCP command.
    // The desktop and --pause still use the same single-instance plugin.
    let mut args = std::env::args_os().skip(1);
    match args.next().as_deref().and_then(std::ffi::OsStr::to_str) {
        Some("mcp") => return mcp::run(args),
        Some("local-replay-v1") => return replay::run(args),
        Some("--replay-event") if tuldmi_lib::replay_target(args).is_none() => {
            return std::process::ExitCode::from(2);
        }
        _ => {}
    }
    tuldmi_lib::run();
    std::process::ExitCode::SUCCESS
}
