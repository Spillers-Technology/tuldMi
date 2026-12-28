//! One bounded request over inherited stdio. This dispatch never enters the desktop.

use std::ffi::OsString;
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use serde::{Deserialize, Serialize};
use tuldmi_engine::storage::Store;
use tuldmi_engine::types::{HIGHLIGHT_END, HIGHLIGHT_START, SearchQuery, Source};
use uuid::Uuid;

const MAX_REQUEST_BYTES: u64 = 4_096;
const MAX_SPAN_MS: i64 = 5 * 60_000;
const MAX_TURNS: usize = 80;
const MAX_TEXT: usize = 500;
const MAX_LABEL: usize = 80;

#[derive(Deserialize)]
#[serde(tag = "op", rename_all = "snake_case", deny_unknown_fields)]
enum Request {
    Status,
    Window { from_ms: i64, to_ms: i64 },
    Search { query: String },
}

#[derive(Serialize)]
struct Response {
    version: u32,
    status: &'static str,
    turns: Vec<Turn>,
    truncated: bool,
}

#[derive(Serialize)]
struct Turn {
    event_id: Uuid,
    segment_id: Uuid,
    start_ms: i64,
    end_ms: i64,
    speaker: String,
    text: String,
    phone: Option<bool>,
    audio: Option<bool>,
}

impl Response {
    fn status(status: &'static str) -> Self {
        Self {
            version: 1,
            status,
            turns: Vec::new(),
            truncated: false,
        }
    }
}

fn limited(value: &str, max: usize, truncated: &mut bool) -> String {
    let mut chars = value.chars();
    let output = chars.by_ref().take(max).collect();
    *truncated |= chars.next().is_some();
    output
}

fn speaker(source: Source, mixed: bool, label: Option<&str>) -> &str {
    label
        .filter(|label| !label.trim().is_empty())
        .unwrap_or(match (source, mixed) {
            (_, true) => "Unknown speaker",
            (Source::Mic, false) => "Me",
            (Source::System, false) => "Remote",
        })
}

fn respond(dir: &Path, request: Request) -> Response {
    match &request {
        Request::Window { from_ms, to_ms }
            if !(0..=MAX_SPAN_MS).contains(&to_ms.saturating_sub(*from_ms)) =>
        {
            return Response::status("bad_request");
        }
        Request::Search { query } if query.trim().is_empty() || query.chars().count() > 256 => {
            return Response::status("bad_request");
        }
        _ => {}
    }
    if !dir.join("tuldmi.db").is_file() {
        return Response::status("missing_history");
    }
    let store = match Store::open_read_only(dir) {
        Ok(store) => store,
        Err(tuldmi_engine::Error::Other(error))
            if matches!(
                error.as_str(),
                "the history was written by a newer tuldMi"
                    | "open tuldMi once to update its history first"
            ) =>
        {
            return Response::status("incompatible_history");
        }
        Err(_) => return Response::status("locked"),
    };
    if !store
        .load_settings()
        .is_ok_and(|settings| settings.replay_with_rsrewind)
    {
        return Response::status("disabled");
    }

    let mut response = Response::status("ready");
    match request {
        Request::Status => {}
        Request::Window { from_ms, to_ms } => {
            let Ok(turns) = store.replay_turns(from_ms, to_ms) else {
                return Response::status("unavailable");
            };
            response.truncated = turns.len() > MAX_TURNS;
            for turn in turns.into_iter().take(MAX_TURNS) {
                response.turns.push(Turn {
                    event_id: turn.event_id,
                    segment_id: turn.segment_id,
                    start_ms: turn.start_ms,
                    end_ms: turn.end_ms,
                    speaker: limited(
                        speaker(turn.source, turn.mixed, turn.speaker.as_deref()),
                        MAX_LABEL,
                        &mut response.truncated,
                    ),
                    text: limited(turn.text.trim(), MAX_TEXT, &mut response.truncated),
                    phone: Some(turn.phone),
                    audio: Some(turn.audio),
                });
            }
        }
        Request::Search { query } => {
            let Ok(hits) = store.search(&SearchQuery {
                text: query,
                limit: Some(MAX_TURNS as u32 + 1),
                ..SearchQuery::default()
            }) else {
                return Response::status("unavailable");
            };
            response.truncated = hits.len() > MAX_TURNS;
            for hit in hits.into_iter().take(MAX_TURNS) {
                response.turns.push(Turn {
                    event_id: hit.event_id,
                    segment_id: hit.segment_id,
                    start_ms: hit.at,
                    end_ms: hit.at,
                    speaker: limited(
                        speaker(hit.source, hit.mixed, hit.speaker.as_deref()),
                        MAX_LABEL,
                        &mut response.truncated,
                    ),
                    text: limited(
                        &hit.snippet.replace([HIGHLIGHT_START, HIGHLIGHT_END], ""),
                        MAX_TEXT,
                        &mut response.truncated,
                    ),
                    phone: None,
                    audio: None,
                });
            }
        }
    }
    // Revocation during a read drops the whole response.
    if !store
        .load_settings()
        .is_ok_and(|settings| settings.replay_with_rsrewind)
    {
        return Response::status("disabled");
    }
    response
}

pub fn run(mut args: impl Iterator<Item = OsString>) -> ExitCode {
    let dir = match args.next() {
        None => tuldmi_mcp::default_data_dir(),
        Some(flag) if flag == "--data-dir" => {
            args.next().filter(|dir| !dir.is_empty()).map(PathBuf::from)
        }
        _ => None,
    };
    let Some(dir) = dir.filter(|_| args.next().is_none()) else {
        return ExitCode::from(2);
    };
    let mut input = Vec::new();
    if io::stdin()
        .lock()
        .take(MAX_REQUEST_BYTES + 1)
        .read_to_end(&mut input)
        .is_err()
        || input.len() as u64 > MAX_REQUEST_BYTES
    {
        return ExitCode::from(2);
    }
    let response = match serde_json::from_slice::<Request>(&input) {
        Ok(request) => respond(&dir, request),
        Err(_) => Response::status("bad_request"),
    };
    let mut output = io::stdout().lock();
    if serde_json::to_writer(&mut output, &response).is_err() || output.flush().is_err() {
        return ExitCode::FAILURE;
    }
    ExitCode::SUCCESS
}
