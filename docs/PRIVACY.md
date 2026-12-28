# Privacy

Shared library is a separate opt-in for queued and future speech. The homelab keeps audio, transcripts, capture time, source and the laptop label under your Authentik account. Its retention policy governs those copies. Delete them from Shared timeline. Local deletion controls apply to the local copy. See [server setup](SERVER.md).

tuldMi records conversations. That makes privacy the product, not a feature. This document says
exactly what happens to your audio, in plain terms, and what tuldMi does **not** do yet.

## What tuldMi captures

- **Microphone** (labelled **Me**) and **system audio** — what your computer plays, e.g. the other
  side of a call (labelled **Remote**). Each can be turned off independently, and both stop
  completely when you pause.
- Only **speech** is kept. A voice-activity detector runs on your device and discards silence and
  non-speech before anything is written to disk. (It isn't perfect: loud non-speech sound can
  occasionally be kept, and very quiet speech can be missed.)
- "Remote" means "whatever came out of your speakers". With **speaker separation** switched on
  (Settings → Transcription → Speakers, off by default), tuldMi labels the voices in it Speaker
  1, Speaker 2… within each conversation. See [Speaker separation](#speaker-separation).

## Where it goes

In the default local mode, everything stays on your computer unless you enable AI assistant access (below).

Paths below are for Windows; on macOS the folder is
`~/Library/Application Support/com.spillerstech.tuldmi/`. The Linux preview uses
`$XDG_DATA_HOME/com.spillerstech.tuldmi/`, normally `~/.local/share/com.spillerstech.tuldmi/`.

| What | Where (Windows) |
|---|---|
| Transcripts, settings, index | `%APPDATA%\com.spillerstech.tuldmi\tuldmi.db` |
| Retained speech audio | `%APPDATA%\com.spillerstech.tuldmi\audio\` (encrypted Ogg Opus since desktop 0.8.0) |
| Transcription and speaker models | `%APPDATA%\com.spillerstech.tuldmi\models\` |
| Logs | `%APPDATA%\com.spillerstech.tuldmi\logs\` — technical events only, never transcript text or audio |

Settings → Privacy & data → *Open data folder* takes you there.

- **No telemetry, analytics or crash reporting.** Default transcription runs
  locally with whisper.cpp.
- **In local mode, network requests made by tuldMi itself** are model downloads, and only when you click
  *Download*: a transcription model, and optionally the two speaker-separation models. They go
  to Hugging Face (huggingface.co), show the size first, and each file is verified with SHA-256.
- **AI assistants (MCP), off by default.** If you turn on Settings → Privacy & data → *AI
  assistants*, an assistant you connect (Claude, Cursor, Codex, …) can read your transcripts
  through MCP, and **it sends what it reads to its AI provider**. tuldMi itself makes no network
  request for this. By default the assistant can read the last 30 days of Me transcripts.
  Me includes microphone recordings and single-input Phone Link imports, both of which may
  contain other voices. Enabling Remote adds system audio transcripts and mixed phone
  conversations. Audio requires separate permission. Get people's agreement before sharing.
  Turning access off takes effect on the assistant's next request and turns Remote and audio
  off too. The MCP server logs which
  tool ran and how many results, never what was asked or said. Software running as you may also be able to
  request the local keys or read an unlocked session outside MCP. Give that access only to
  software you trust. Details in [the assistant guide](mcp.md).

- **Local replay with rsRewind is off by default in the 0.9.0 Intel Mac preview.** The published 0.8.0 release lacks this feature. When you allow local replay in Privacy & data,
  a compatible rsRewind can display local transcript text, including remote speakers and imports.
  Other programs running under the same login can request text while the permission is enabled.
  The apps use an inherited pipe on the same Mac. Audio stays in the tuldMi player. Screen recorders
  can save visible conversations as pixels. Pause capture before displaying sensitive turns.
  Disable the permission in tuldMi to revoke access for all local readers. Disconnect in
  rsRewind to clear the current session. AI assistant access is separate. [Replay guide](replay.md)

### Optional server processing

Settings → Transcription → **Enable server uploads** opts in to sending **existing queued
recordings and future speech** to the configured server. Authentik uses device sign-in in your
browser; tokens stay in memory, never SQLite, settings or logs. Sign in again after restarting.
The library, capture, playback and durable queue remain on this device. Failed uploads remain
queued and retain audio. **Use local processing** stops future uploads; an upload already in
flight can finish. Deleting local audio or history before the final upload authorization
also stops dispatch for those clips. A request already authorized can finish, so check
Shared timeline separately when removing a recording. Already-uploaded audio is subject to the server operator's policies. The
included worker cleans up temporary uploads after each request. Only the shared library
endpoint archives recordings and transcripts. After deletion or expiry it keeps the account
identifier and clip UUID to prevent retries from restoring that clip. Device encryption does
not protect the shared server or its backups. This cannot guarantee another server's behavior or infrastructure policies.
See [server setup](SERVER.md).

### Optional OpenAI processing

Enabling OpenAI uploads uses your saved API key and sends queued and future retained speech directly
to OpenAI. Saving a key alone does not enable uploads. The key is protected by Windows
Credential Manager and persists across restarts; it is not stored in the database, exports or
logs. The frontend only receives whether a key is present. Remove it with **Remove saved key**;
deleting recording history does not remove credentials. OpenAI's handling/retention policies
apply to uploaded audio. The included homelab worker's behavior does not describe OpenAI.
See [cloud costs and setup](CLOUD-COSTS.md).

## How long it stays

- **Transcripts** are kept until you delete them.
- **Audio** follows your retention setting: delete right after transcription, keep 7 days, keep
  30 days (default), or keep forever. Audio still waiting to be transcribed is never deleted by
  retention.
- **Exception: clips too quiet to transcribe.** When a clip is too quiet for the transcriber to
  try, it has no transcript, so "delete right after transcription" doesn't remove it at once.
  Since v0.1.1 it is removed 24 hours after recording (retention is checked every 10 minutes, so
  allow a few minutes more), which leaves time to play it. **v0.1.0 kept that audio until you
  deleted it**, including any quiet speech from the other side of a call; installing v0.1.1
  removes those older clips at its first check. The 7- and 30-day settings treat these clips like
  any other audio. They show as "Too quiet to transcribe" in the timeline, where you can delete
  them sooner.
- Retention runs every 10 minutes, so audio can outlive its setting by up to that long.
- You can delete one conversation's audio, one conversation entirely, or all history
  (Settings → Privacy & data). Deletion removes the database rows and the audio files.

## Always visible, always stoppable

- On Windows and macOS the tray or menu bar icon shows whether tuldMi is recording, paused, or having device trouble.
- Pause from the main window on every desktop. Windows and macOS also offer a global shortcut (default **Ctrl+Shift+`** on Windows, **⌥⌘`** on a Mac).
  Paused means the devices are closed — nothing is captured at all.
- On Windows and macOS, closing the window keeps recording. The first time, tuldMi offers to pause.
- On Linux, minimizing keeps recording and closing the window stops it. The window title
  shows capture status. The pause shortcut works while the window has focus.
- tuldMi has no hidden or covert mode and never will.

## Your responsibility

Recording conversations is regulated. Many places require the consent of everyone being
recorded, and many workplaces have policies about recording calls and meetings. **You are
responsible for complying with the laws and policies that apply to you.** When in doubt, tell
people you're using tuldMi, or pause it.

## Local encryption

**Desktop 0.8.0 and later.** The app encrypts transcripts, settings, search indexes and the
recording queue in SQLCipher. It encrypts each retained audio clip separately with AES-256-GCM.
Playback and transcription open the clip in memory. Filenames, directory dates, sizes, file
times, downloaded models and technical logs remain visible. Older desktop releases, including
the 0.7.0 preview, rely on OS account and disk protection.

- **Windows** uses [DPAPI](https://learn.microsoft.com/en-us/windows/win32/api/dpapi/nf-dpapi-cryptprotectdata)
  under your Windows account to protect the randomly generated library keys.
- **macOS** keeps the keys in your login Keychain. Your Mac may ask for permission when
  the desktop or MCP process needs the keys, particularly after an update.
- **Linux preview** stores the library keys in the desktop Secret Service. Unlock your
  keyring before starting the app. Retain the keyring and data directory together.
- **Android alpha** uses [Android Keystore](https://developer.android.com/privacy-and-security/keystore)
  to wrap a separate key for each installation. Visit headers, audio and transcript details
  are encrypted before SQLite sees them. IDs, relationships, lengths and processing states
  remain visible. Screen unlock controls access to the interface. Recording and queued work
  can continue with the screen locked. See [Android setup](android.html).

### Upgrading and keeping access

**Upgrading from 0.7.0?** Its local library may contain readable audio and transcripts. Before starting a newer build, quit tuldMi and connected assistants. On Mac, copy the entire closed `~/Library/Application Support/com.spillerstech.tuldmi/` folder to protected storage. Keep your original Mac login and Keychain available.

For every upgrade, quit the old app and disconnect any assistants first. Keep a protected backup of the closed
library until you verify playback and search. The first desktop launch needs space for
another database and the largest clip. It converts existing recordings and checks the
encrypted database before replacing the old one. Until that finishes, some original files
can still be readable. If interrupted, reopen the new version with the same account.
Keep the entire folder together, including `tuldmi.key` or `tuldmi.key.pending`.
Avoid downgrading or renaming files inside it.

If a damaged recording, incomplete file or filesystem link blocks conversion, the app
stops before replacing the database. Keep a protected copy of the whole folder, including
any `.part` files and the pending key. Restore the matching original file from your
pre-upgrade backup or get help identifying it. Do not discard the pending key, even if
the database still looks unencrypted. Some clips may already need it.

A folder copy alone is insufficient for recovery. Keep your original account and OS key
store available. A lost key can make the history permanently unreadable. tuldMi has no
recovery key and stops if it cannot unlock the library. For a portable copy of your words,
export them while you still have access and protect the exported file separately.

### What remains exposed

Encryption protects stored content against someone who only obtains the files. Software
running as you, anyone using the unlocked app and a compromised device can still access
content. Memory may be paged to disk. Keep device encryption and screen lock enabled.
Copies in older backups, filesystem snapshots, clipboard history, exports, shared libraries,
assistant responses and remote processing services have their own protections. Upgrading
cannot erase old data from snapshots or guarantee secure erasure on flash storage.

## Music detection

On by default (Settings → Transcription → *Skip music*). A small sound classifier that ships with
tuldMi (CED-tiny, run by `tuldmi-speakers`) scores each stretch of audio on your computer; music
without speech is kept as a collapsed Music row and not transcribed. Nothing is downloaded or
sent anywhere. The audio follows your retention setting, with one exception: under *Delete after
transcription*, a music clip's audio is kept for 24 hours after it was judged music (a clip too
quiet to transcribe gets 24 hours from when it was recorded), so that **Transcribe anyway** can
still fix a mistake. Clean-up runs periodically, so removal can come a little later. After that the
audio is removed and the row can no longer be transcribed.

## Speaker separation

Off by default. When you switch it on (Settings → Transcription → Speakers):

- **It runs on your computer**, in a separate helper program (`tuldmi-speakers`) that tuldMi
  starts and stops. It's given audio only, never text, and has no network access of its own.
- **Voice fingerprints stay in memory.** To keep one label per person through a conversation,
  tuldMi computes a numeric "embedding" of each voice it hears. That is biometric information
  about other people, so it is never written to disk or logged: it lives only in the app's
  memory, for the current conversation, and is dropped when the conversation ends (3 minutes
  without speech, or midnight), as soon as you switch separation off, or when you quit. After a restart tuldMi
  can't tell that a voice is someone it heard before; it keeps numbering instead.
- **Names you type are stored** with your transcripts (renaming "Speaker 2" to "Dana" saves
  "Dana"). Once you delete all the speech a name labelled, the name is erased within a day
  (the speaker goes back to "Speaker 2").
- **AI assistants** see speaker names only if you let them read the other side of calls
  (*Include the other side (Remote)*); names are part of Remote.
- **Separate past recordings** works only on conversations whose audio you kept, and changes only
  the labels, never the words.

