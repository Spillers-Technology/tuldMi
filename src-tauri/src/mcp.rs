//! Headless entry point. No desktop setup, device enumeration or history migration.
use std::ffi::OsString;
use std::io::{BufReader, stdin, stdout};
use std::path::PathBuf;
use std::process::ExitCode;

const USAGE: &str = "tuldmi mcp [--data-dir <directory>] [--version | --help]";

pub fn run(mut args: impl Iterator<Item = OsString>) -> ExitCode {
    let mut data_dir = None;
    while let Some(arg) = args.next() {
        match arg.to_str() {
            Some("--data-dir") if data_dir.is_none() => {
                let Some(dir) = args.next().filter(|dir| !dir.is_empty()) else {
                    eprintln!("{USAGE}");
                    return ExitCode::from(2);
                };
                data_dir = Some(PathBuf::from(dir));
            }
            Some("--version") => {
                println!("tuldmi mcp {}", env!("CARGO_PKG_VERSION"));
                return ExitCode::SUCCESS;
            }
            Some("--help" | "-h") => {
                println!("{USAGE}\nServe history to an MCP client over stdio. Access is off until enabled in Settings > Privacy & data > AI assistants.");
                return ExitCode::SUCCESS;
            }
            _ => {
                eprintln!("{USAGE}");
                return ExitCode::from(2);
            }
        }
    }
    let Some(data_dir) = data_dir.or_else(tuldmi_mcp::default_data_dir) else {
        eprintln!("tuldmi mcp could not find the data folder. Pass --data-dir.");
        return ExitCode::from(2);
    };

    // Reserve stdout for protocol messages. Keep the existing privacy-filtered audit on stderr.
    tracing_subscriber::fmt()
        .with_writer(std::io::stderr)
        .with_ansi(false)
        .with_target(false)
        .init();
    let server = tuldmi_mcp::McpServer::new(
        data_dir,
        std::env::current_exe().ok(),
        env!("CARGO_PKG_VERSION"),
    );
    match tuldmi_mcp::serve(&server, BufReader::new(stdin().lock()), stdout().lock()) {
        Ok(()) => ExitCode::SUCCESS,
        Err(_) => ExitCode::FAILURE,
    }
}
