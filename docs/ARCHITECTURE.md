# tuldMi architecture

tuldMi is three layers with one-way dependencies:

```
src/ (React + TypeScript, Vite)          the product surface; never touches devices or disk
  └── IPC: Tauri commands + events (docs/IPC.md)
src-tauri/ (Tauri 2 shell)               window, tray, global shortcut, autostart, command glue
  └── tuldmi-engine (crates/engine)      everything that captures, decides, stores, transcribes
        └── tuldmi-speakers (crates/speakers)  child process: who spoke when (sherpa-onnx)
tuldmi mcp (crates/mcp)                 same executable, headless stdio and read-only history
```

The engine has no Tauri dependency and is tested on its own (`cargo test -p tuldmi-engine`).

## The pipeline

```
 device callback (cpal / WASAPI)          [capture thread per source, provider-owned]
   │  copy buffer, try_send ──► bounded channel shared by all sources
   │                            (512 buffers ≈ 5 s total; ≈ 2.5 s each with two sources)
   │                            full ⇒ drop + count + notice
   ▼
 tuldmi-proc                              [one thread, all sources]
   ToMono16k (downmix + rubato sinc resample to 16 kHz)
   ├─► LevelMeter ──► Levels @ ~30 Hz ──► UI meters (real signal, never simulated)
   └─► SpeechDetector (Silero v6 via whisper.cpp ggml; energy fallback)
         └─► Segmenter (pre-roll 300 ms, post-roll 700 ms, hysteresis, 30 s max with
               overlap-split, 2 s idle history; memory bounded)
               └─► SpeechSegment ──► encode_ogg_opus → Store::write_audio (sealed, atomic)
                                     └─► Store::insert_event_with_id (event + asset + queued job, one txn)
                                           └─► EventUpserted ──► UI; wake ASR
 tuldmi-asr                               [one thread]
   Store::next_job ─► Store::decode_audio ─► WhisperProvider::transcribe
   ─► (system event, separation on) samples ─► tuldmi-speakers ─► conversation tracker ─►
       split segments by speaker (docs/design/speakers.md) ─► save_transcript(_with_speakers)
   ─► (retention = delete-after-transcription ⇒ expire audio, unless the energy gate
       skipped inference: that audio was never transcribed and is kept) ─► EventUpserted
   idle: "Separate past recordings", one stored system event at a time
 tuldmi-house                             [one thread]
   retention sweep (start, every 10 min, and on a retention settings change; one bounded
   SQL update), orphan sweep (start), device recovery + default-device following (every 3 s)
 tuldmi-events                            [one thread]
   the only caller of the shell's EventSink; fed by a bounded queue (Levels and Status
   latest-wins, others dropped when full), so no engine thread ever waits on the UI
```

Capture never waits on encoding, the database, transcription, or the UI. If transcription falls
behind, the queue grows on disk (`transcription_jobs`), not in memory. A source that stops
delivering buffers (WASAPI loopback while nothing plays) is fed synthetic silence once it has
been quiet for `max(min_silence_ms, post_roll_ms)` + 200 ms, so an open segment closes on time
with pre-gap timestamps; when buffers resume, the stream clock is re-based after any open
segment is closed.

### Time

Each stream gets a `StreamClock` anchored at its first buffer; sample positions map to one
monotonic `Instant` timeline and then to wall-clock milliseconds through a single
`(Instant, SystemTime)` anchor taken at engine start. Mic and system timestamps therefore share
one clock even if the wall clock moves while recording. Large device-vs-monotonic drift
(> 250 ms) re-bases the stream anchor.

### Segment boundaries

Speech is never cut silently. Pre-roll comes from the idle history ring, post-roll is kept after
the last speech frame, short pauses (< `min_silence_ms`) stay inside a segment, dips are bridged
by hysteresis, and when a segment hits the maximum length it is split at the lowest-probability
frame in its last 3 s with a 250 ms overlap, so a word straddling the cut appears in both halves.
Pause, device loss and shutdown flush the in-progress segment instead of dropping it.

## Persistence

`data_dir` = `%APPDATA%\com.spillerstech.tuldmi` on Windows,
`~/Library/Application Support/com.spillerstech.tuldmi` on macOS.

```
tuldmi.key           Keychain or Secret Service item ID, or DPAPI-protected keys
tuldmi.db            SQLCipher (WAL), schema in crates/engine/src/storage/migrations/
audio/YYYY/MM/DD/    <event-uuid>.ogg — AES-GCM sealed Ogg Opus, 16 kHz mono, 24 kbps (~3 KB/s of speech)
models/              downloaded ggml Whisper models
logs/                daily-rotated tuldmi.log (no transcript text, no audio content)
```

Tables: `sessions`, `speakers`, `audio_assets`, `audio_events`, `transcript_segments` (+ FTS5
external-content index `transcript_fts` kept in sync by triggers), `transcription_jobs`,
`settings`, `model_installations`. IDs are UUIDv7 text; times are Unix-epoch milliseconds.

Design choices that matter for a long-lived memory database:

- **Source ≠ speaker.** `audio_events.source` (mic/system) is a capture fact; `speaker_id` is an
  identity claim. Mic ⇒ "Me" (`self`) and system ⇒ "Remote" (`remote`). Speaker separation
  (schema 3) labels individual segments with `person` speakers ("Speaker 1", renamable), one set
  per conversation; `speakers.embedding` is never written (voices are matched in memory only).
- **Transcripts outlive audio.** Retention expires `audio_assets` (path nulled, `expired_at` set)
  and never touches transcripts. Audio still waiting for transcription is never expired.
- **Crash safety.** Every mutation is a single transaction; audio files are written atomically
  before the row that references them; the store never unlinks files itself (it returns paths),
  so a crash leaves at worst an orphan file, swept on next start. Interrupted jobs return to
  `queued` and open sessions are closed on startup.
- **rsRewind compatibility.** Same conventions as rsRewind's store (UUIDs, epoch-ms, external
  media files, append-friendly tables), so a future integration can join on time ranges without
  either app depending on the other.

The engine provisions two independent 256-bit keys per desktop library. The macOS login
Keychain holds the secret under a random account ID. Windows uses current-user DPAPI. Linux
uses the desktop Secret Service. Startup serializes provisioning with
`tuldmi.lock`. Read-only MCP and local replay opens require completed provisioning. Both paths check SQLCipher
availability and read the schema with the key before serving queries. Temporary tables stay in memory.

Legacy upgrades checkpoint the WAL, take an exclusive SQLite lock, run
[`sqlcipher_export`](https://www.zetetic.net/sqlcipher/sqlcipher-api/#sqlcipher_export),
preserve the schema version and check integrity. The pending key survives retries. Managed
audio files are replaced individually, followed by the database. Existing sealed files must
authenticate on retry. The app promotes the pending key file after schema initialization.

The writer allocates the event UUID before encoding. Each clip contains a version marker,
a random 96-bit nonce, the ciphertext and a 128-bit GCM tag. Its relative path is authenticated.
Transcription, speaker backfill, playback and MCP share the authenticated reader. Android uses
its own Kotlin VisitStore and Keystore-wrapped AES key. See [Privacy](PRIVACY.md#local-encryption).

## Shell behaviour

On Linux the main window opens visibly, including at login. Minimize keeps capture running.
Close quits and flushes speech. The window title tracks recording state. The pause shortcut
works in the focused window, and desktop key bindings can invoke `tuldmi --pause`.

Windows and macOS use a tray or menu bar icon.

- Closing the window hides it. Capture
  continues and the tray shows it. The first such close while recording explains this in a
  native dialog with a "Pause recording" option.
- Tray: status, pause/resume, open, per-source status, transcription backlog, settings, quit.
  Icons are drawn at runtime per state (recording / paused / idle / error).
- Global shortcut (default `Ctrl+Shift+\``; `Cmd+Alt+\`` on macOS, which reserves `Cmd+Shift+\``) toggles pause from anywhere.
- Launch at login is opt-in (`--minimized` starts in the tray once onboarding is done).
- All commands are `async` (off the UI thread). Playback accepts an event ID and returns authenticated bytes over binary IPC.

## Platform providers

| Platform | Mic | System audio | Status |
|---|---|---|---|
| Windows 10/11 | WASAPI (cpal) | WASAPI loopback on the render endpoint (cpal) | implemented |
| macOS 15.4+ | Core Audio (cpal) | Core Audio process tap (`capture/macos_tap.rs`) | implemented (preview) |
| Linux | PulseAudio input | Selected output's monitor | Debian x64 preview with PulseAudio or PipeWire-Pulse |

### Linux capture

The provider queries the session audio server with `pactl`, matches each output to its
monitor and keeps those monitors out of the microphone list. A `parec` process per enabled
source delivers raw PCM over a socket to the bounded capture queue. No temporary recording
is written. Default-device checks refresh a shared snapshot off the engine thread.
A missing or mismatched route reports a device error and allows the engine to retry.

### macOS system audio

`macos_tap` creates a private, global `CATapDescription` (every process's output, mono mixdown,
playback unaffected) and a private aggregate device whose only member is that tap, then reads it
with an IOProc that follows the same callback contract as cpal (copy, `try_send`, never block). The
tap is device-independent, so there is one System "device" (`macos-system-audio`) and switching
outputs needs no reopen. A watcher thread reports a dead aggregate or a changed buffer layout as
`CaptureMsg::Failed`, and the engine reopens. The capture channel is shared with the replacement
stream, so the IOProc and watcher send into a private channel and a per-stream relay thread
forwards to the engine. `stop` joins the relay first (it makes no Core Audio calls): after that no
buffer or `Failed` from the old stream can arrive, even from a stalled callback. Core Audio
teardown then runs on a worker with a 2 s wait, so a stalled coreaudiod can't hold up the
processing thread. Permission is TCC "System Audio Recording"
(`NSAudioCaptureUsageDescription`); a denial yields silence, which the UI discloses. The shell
adds a macOS app menu (its Quit uses the same flush-first exit as the tray), Dock reopen, an overlay
title bar with native traffic lights, and click-for-menu in the menu bar.

The minimum is **macOS 15.4**, not the tap's 14.4: the timeline plays the stored Ogg Opus clips
in the WebView, and WebKit plays Ogg Opus only from macOS 15.4.

## Testing

- `crates/engine/tests/segmenter.rs` — boundary, split, hysteresis, memory-bound behaviour with
  sample-exact position checks.
- `crates/engine/tests/storage.rs` — migrations, lifecycle, job retry/recovery, FTS5 with hostile
  input, retention semantics.
- `crates/engine/tests/encode_dsp.rs` — Opus round-trip, resampler duration/frequency fidelity.
- `crates/engine/tests/engine.rs` — end-to-end on a fake provider using a real speech recording:
  capture → VAD → segment → Opus + SQLite, monitoring stores nothing, shutdown flushes, device
  loss recovers, export; Silero on real speech; Whisper on real speech (opt-in, needs weights).
- Frontend: Vitest unit tests + headless-Edge screenshots of every surface (`docs/screenshots/`).

## Local conversation replay

In the optional Intel Mac preview, a compatible rsRewind can start the marked macOS bundle's `local-replay-v1` dispatch
using inherited stdio. The dispatch runs before Tauri, opens the existing library
read-only, and checks its dedicated access setting on each read. The protocol carries
bounded text windows and search results with absolute milliseconds. Playback
navigation checks the opt-in, and a cold replay launch suppresses capture autostart.
[Replay guide](replay.md)
