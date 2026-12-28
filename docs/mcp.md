---
title: Using tuldMi from an AI assistant (MCP)
---

# Using tuldMi from an AI assistant (MCP)

**Use the command shown in Settings for your installed version.** The 0.8.0 downloads
use the separate `tuldmi-mcp` helper. The single-executable examples below apply to
the 0.9.0 Intel Mac preview and newer builds with the built-in `tuldmi mcp` command.

Ask an assistant “What did Dana say about the deadline on Tuesday's call?” or “Where did
I promise to send the deck?” It can search and read transcripts through the
[Model Context Protocol](https://modelcontextprotocol.io). The assistant starts tuldMi
over stdio. tuldMi opens no network port and makes no network request for MCP.

## Before you turn it on

**Assistants send what they read to their AI provider**, which usually runs on the provider's
servers. Turning this on is a way part of your history can leave your computer through that
assistant. It is **off** until you turn it on in tuldMi: **Settings › Privacy & data › AI
assistants**. A dialog says what will be shared first.

By default, enabling access shares the **last 30 days** of **Me** transcripts. Me includes
your microphone and single-input Phone Link imports. Both can contain other people's
voices. Get their agreement before sharing. Mixed phone conversations are excluded
unless you enable **Include the other side (Remote)**.

An assistant cannot do any of the following.

- Read system audio transcripts (Remote) unless you include them.
- Fetch audio unless you share it.
- Resume recording, delete anything, export, or change settings. It can pause recording.

Turning access off, or narrowing it, takes effect on the assistant's next request.

These limits govern requests through MCP. The MCP process opens the encrypted desktop library
read-only. Run the desktop app first to upgrade an existing library.
An assistant with permission to run local programs as you may have other ways to access an
unlocked library or request OS keys. See [local encryption](PRIVACY.md#local-encryption).

## Connect your assistant

Open **Settings › Privacy & data › AI assistants**. Check the command shown there for
your installed version. The **Copy** button gives you a Claude Code command for PowerShell
on Windows or a shell on macOS and Linux.

**Upgrading an existing connection** — If Settings still shows `tuldmi-mcp`, keep the
old command with that build. Once Settings shows the desktop path followed by `mcp`,
disconnect the old server. Edit the existing client entry to point to the app and insert
`mcp` as the first argument. Keep any other arguments after it. Restart the connection.
The installer leaves client files and sharing preferences alone.

| Platform | Command path | First argument |
|---|---|---|
| Windows | `%LOCALAPPDATA%\tuldMi\tuldmi.exe` | `mcp` |
| macOS | `/Applications/tuldMi.app/Contents/MacOS/tuldmi` | `mcp` |
| Linux preview | `/usr/bin/tuldmi` | `mcp` |

Use the full path from Settings. On Windows, expand `%LOCALAPPDATA%` first. The Vulkan build
requires its loader for both modes. Launching the app without the `mcp` argument opens the
desktop. The MCP command works whether the desktop is open or closed.

For **Claude Code**, a new Windows entry in PowerShell looks like this.

```powershell
claude mcp add tuldmi -- "$env:LOCALAPPDATA\tuldMi\tuldmi.exe" mcp
```

For **Claude Desktop** or **Cursor**, use this server entry in `claude_desktop_config.json`
or `.cursor/mcp.json`. Replace the example Mac path as needed. In JSON, write each
Windows backslash as `\\`.

```json
{
  "mcpServers": {
    "tuldmi": {
      "command": "/Applications/tuldMi.app/Contents/MacOS/tuldmi",
      "args": ["mcp"]
    }
  }
}
```

For **Codex CLI**, edit `~/.codex/config.toml`. This example uses the Linux path.

```toml
[mcp_servers.tuldmi]
command = "/usr/bin/tuldmi"
args = ["mcp"]
```

Restart the assistant's connection after changing what is shared, so its list of tools refreshes.

## Tools

| Tool | What it does |
|---|---|
| `search` | Find words in transcripts, with Me/Remote and time filters (at most 50 matches) |
| `recent` | The latest speech, or what came before a time (at most 100 events) |
| `conversation_at` | The conversation around a time, grouped like the timeline (events less than 3 minutes apart) |
| `get_event` | One event's full transcript with the time of each segment |
| `get_audio` | One event's recording, Ogg Opus, at most 4 MiB (only if you share audio) |
| `get_status` | Whether access is on, what it allows, and how much history is in reach (always available) |
| `pause_recording` | Pause tuldMi now. It can't resume; only you can |

Times can be RFC 3339, `YYYY-MM-DD HH:MM`, `YYYY-MM-DD`, or an age such as `30m`, `2h`, `7d`; local
times use this computer's time zone. The `me` source includes single-input phone imports.
The `remote` source is what the computer played. With both sources enabled, omit the
source filter to include mixed phone conversations labelled `conversation`.
Transcripts are machine-made and can contain mistakes.

The Intel Mac replay preview preserves existing time strings in structured results. Event and conversation ranges add
`started_ms` and `ended_ms`, search hits add `at_ms`, and event segments add `at_ms` and
`ended_ms`. These are signed Unix milliseconds for joining with screen history. [Local replay](replay.md)
uses a separate access switch.

If tuldMi isn't running, `pause_recording` says so; the launched copy exits at once without recording
or showing anything.

## Separated speakers

When tuldMi has separated the other side of a call into speakers (Settings → Transcription →
Speakers), results name them: event text marks each change of speaker ("Speaker 1: … Dana: …"),
`get_event` segments carry a `speaker`, events list their `speakers`, and search matches say who
said them. Speech nobody could be sure about stays "Remote". Speaker names are part of Remote, so
an assistant sees them only with *Include the other side (Remote)* on.

## Music

Events tuldMi judged music have no text and `"music": true` (listed as "(music)").

## What is logged

The MCP server writes one line per call to standard error, which assistants show in their MCP logs:
the tool's name, a call number, whether it ran or was refused, the number of results and how long
it took. Never what was asked, transcript text, audio, or the assistant's request ids.

Supported protocol versions: `2025-11-25`, `2025-06-18`, `2025-03-26` (with JSON-RPC batches),
`2024-11-05`. Clients send `initialize`, then `notifications/initialized`, before using tools. The
server exits when standard input closes. No HTTP endpoint, resources, prompts or subscriptions.
