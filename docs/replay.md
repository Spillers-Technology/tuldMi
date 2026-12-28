---
title: Replay a conversation alongside rsRewind
---

# Replay a conversation alongside rsRewind

> **Apple Silicon and Intel Mac preview · macOS 15.4 or later.** This feature requires tuldMi 0.9.0 and rsRewind 0.3.0 with local replay support. The universal Mac ZIP for tuldMi 0.8.0 lacks this feature. Both products work independently.

> **Coming from 0.7.0?** Quit tuldMi and connected assistants, then [protect a backup of the entire closed library](PRIVACY.md#upgrading-and-keeping-access) before opening a newer build. The first launch converts older local history to encrypted storage. Keep the original login and Keychain available. Verify search and playback before retiring the backup.

## Check the matching builds

Open **Apple menu → About This Mac**. A chip name beginning with Apple M means [Apple Silicon](#apple-silicon). An Intel processor means [Intel](#intel). Choose both apps from the same section below.

If a file is missing, keep your current apps. A successful checksum confirms that your download matches the published file. These previews lack Apple notarization.

### Apple Silicon

On an **M-series Mac** with macOS 15.4 or later, download each file and its matching `.sha256` from **Assets**.

- [tuldMi 0.9.0 for Apple Silicon and checksum](https://github.com/Spillers-Technology/tuldMi/releases/tag/shared-library-preview-0.9.0-20261228) · `tuldMi_0.9.0_aarch64.dmg`
- [rsRewind 0.3.0 for Apple Silicon and checksum](https://github.com/spilloid/rsRewind/releases/tag/shared-library-preview-0.3.0-20261228) · `rsRewind-0.3.0-macos-arm64.zip`

In Terminal, run both commands in the download folder. Check that each prints `OK`.

```sh
shasum -a 256 -c tuldMi_0.9.0_aarch64.dmg.sha256
shasum -a 256 -c rsRewind-0.3.0-macos-arm64.zip.sha256
```

Read [Before opening either app](#before-opening-either-app), then open the tuldMi disk image and unzip rsRewind.

### Intel

On an **Intel Mac** with macOS 15.4 or later, download each disk image and its matching `.sha256` from **Assets**.

- [tuldMi 0.9.0 for Intel and checksum](https://github.com/Spillers-Technology/tuldMi/releases/tag/intel-preview-0.9.0-20261228) · `tuldMi_0.9.0_x64.dmg`
- [rsRewind 0.3.0 for Intel and checksum](https://github.com/spilloid/rsRewind/releases/tag/intel-preview-0.3.0-20261228) · `rsrewind-v0.3.0-macos-x86_64.dmg`

In Terminal, run both commands in the download folder. Check that each prints `OK`.

```sh
shasum -a 256 -c tuldMi_0.9.0_x64.dmg.sha256
shasum -a 256 -c rsrewind-v0.3.0-macos-x86_64.dmg.sha256
```

## Before opening either app

**Try the previews in a separate macOS account with synthetic history.** A second app copy under your regular login still opens the same library. Before upgrading, quit both apps and connected assistants and [back up your closed library](PRIVACY.md#upgrading-and-keeping-access). Opening the new tuldMi converts a 0.7.0 library in place.

Both previews use ad hoc signing and lack Apple notarization. macOS may request recording permissions or Keychain access again. An older recorder can capture visible transcript text. Pause it before showing sensitive turns.

## Connect

Keep both compatible app bundles in Applications or your account's Applications folder. Test with disposable data first. tuldMi keeps your recordings and handles playback.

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
