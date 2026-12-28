---
title: Replay a conversation alongside rsRewind
---

# Replay a conversation alongside rsRewind

> **Preview:** This opt-in integration is for compatible macOS candidate builds. It is not included in the published tuldMi 0.8.0 release. Keep both compatible apps in Applications or your account's Applications folder. tuldMi remains the owner of your conversation history. You can use either app on its own.

1. In tuldMi, open **Settings → Privacy & data → Local replay** and turn on **Show my conversations in rsRewind**.
2. In rsRewind, expand **Conversation** and choose **Connect tuldMi**. The **Conversations** search scope searches transcripts. **All** adds screen text results. Choosing a turn moves the screen timeline to that moment.
3. Use **Open in tuldMi** to open the selected speech event in tuldMi. Use its player if the recording is still retained. In an expanded tuldMi event, choose **Show in rsRewind** for the turn you want to cue.
4. In tuldMi, enable **Open history in rsRewind** if you want the menu bar's **Open history** action to prefer rsRewind. The same menu offers **Open tuldMi** for the standalone timeline.

## Synthetic support note example

This walkthrough uses only labeled synthetic demo data. The speaker turns are simulated. The screen images come from a disposable three-display history.

![Synthetic rsRewind history with a print queue error on the selected display and nearby transcript turns.](assets/replay/replay-dark.png)

| Time (UTC) | tuldMi event | rsRewind screen history |
| --- | --- | --- |
| `12:00:10.125` | `synthetic-event-1`: “There's the error again.” | `this:3`: print queue error `0x80070005` (Access denied) |
| `12:00:22.375` | `synthetic-event-2`: screen capture was paused before switching to a private dashboard. | No screen evidence during the pause. |
| `12:00:40.625` | `synthetic-event-3`: “The retest passed after the cache reset.” | `this:13`: retest passed |

**Work and verification** · Jordan reports a cache reset and a successful retest. The retest dialog confirms a test page reached the queue. The recording gap leaves the intervening actions unverified.

**Next action** · Ask Jordan to confirm the next print job from the service desk.

In rsRewind, right-click the display preview and choose **Copy region**. Check the highlighted area before you copy it. Only include the two dialogs in the support note.

![A crop isolates the print error. Everything outside the dialog is dimmed.](assets/replay/region.png)

<figure>
  <img src="assets/replay/error.png" width="889" height="269" alt="Synthetic print queue error dialog showing error 0x80070005, Access denied.">
  <figcaption><code>synthetic-event-1</code> corresponds to the synthetic print queue error on <code>this:3</code>.</figcaption>
</figure>

<figure>
  <img src="assets/replay/retest-dialog.png" width="889" height="269" alt="Synthetic retest dialog showing that test job 8041 passed.">
  <figcaption><code>synthetic-event-3</code> corresponds to the synthetic passed retest on <code>this:13</code>.</figcaption>
</figure>

Times on the transcript panel include the computer's local UTC offset. The timeline only correlates by wall-clock time. A phone recording displayed near a screen frame can be from a different place or call. When the recorded clocks disagree, set a temporary alignment offset in milliseconds in rsRewind. A positive offset shifts the turn's screen cue later. **Reset** restores the original alignment.

## Access and troubleshooting

![rsRewind Settings shows the recording interval. Viewing a turn leaves that interval unchanged.](assets/replay/settings.png)

- Access is disabled on first install and upgrade unless you turn it on. It includes text from your local history, including remote speakers and phone imports. Any process under the same login can request text while this permission is on. rsRewind reads a small time window near the screen cursor and bounded search results over a local pipe. Audio stays in tuldMi. rsRewind MCP has no tuldMi transcript tool. Screen recorders can save visible transcripts as pixels, and OCR or image sharing can expose that text through screen history. Pause capture before displaying sensitive turns.
- Local replay and AI assistant access have independent settings. Turning on local replay does not enable either MCP server. Turn off local replay in tuldMi to revoke permission. **Disconnect tuldMi** clears the open rsRewind session. rsRewind also refreshes results during the session and expires them if the library stops responding.
- An older tuldMi installation may have an MCP helper and still lack this local replay interface. Upgrade to a compatible desktop preview before connecting. A missing or locked history produces a status in the Conversation panel. Open tuldMi in a signed-in session if macOS still needs to grant its new executable access to the Keychain.
- Both apps keep their own retention settings. Deleting a tuldMi event removes it from subsequent local reads. Expired audio leaves transcript text available until the event is deleted. Opening a turn never starts capture.

## Disposable transport fixture

These commands use a fresh directory supplied by the operator. Run the build on an appropriate worker. On macOS the CLI opening the fixture library may require the device user's Keychain approval.

```sh
TULDMI_REPLAY_FIXTURE_DIR=/absolute/path/new-replay-data \
  cargo test --locked -p tuldmi --no-default-features --test mcp_protocol \
    make_support_replay_fixture -- --ignored --exact

printf '%s' '{"op":"window","from_ms":1796126410125,"to_ms":1796126440625}' |
  target/debug/tuldmi local-replay-v1 --data-dir /absolute/path/new-replay-data

target/debug/tuldmi mcp --data-dir /absolute/path/new-replay-data
```

The fixture supplies one conversation with turns at 12:00:10.125Z, 12:00:22.375Z and 12:00:40.625Z on December 1, 2026. After MCP initialization, call `conversation_at` with `{"time":"2026-12-01T12:00:10.125Z"}` and request each event with `get_event`. Each first segment's `at_ms` is the corresponding screen lookup time. Generate a second fixture with `TULDMI_REPLAY_REMOTE=off` to exercise the assistant's Remote restriction. Local replay stays authorized in both fixtures.

The local interface accepts one JSON request and EOF, and responds with a versioned JSON object. The bundled marker protects older desktop builds from accidental invocation. It is an internal desktop interface. For assistant setup, use the command shown in your version of tuldMi. [AI assistant guide](mcp.md)
