# tuldMi Android engineering preview

**Synthetic data only.** This preview has no physical-device sign-off. Never record clients or identifying details. Get everyone’s permission before testing. Real use requires the privacy and reliability checks in [issue 32](https://github.com/Spillers-Technology/tuldMi/issues/32), organizational authorization, applicable consent and an approved data-handling workflow.

## Try a fictional visit

1. Use a 64-bit ARM phone running Android 10 (API 29) or later with an up-to-date Android System WebView and a secure screen lock. Check the APK’s SHA-256 against the handoff record before opening it. Allow installation for the file manager if required, then revoke that permission. An authorized ADB host can use `adb install -r <apk>`. For upgrades, keep the same package and signing certificate and install over the previous build. Uninstalling destroys local history.
2. Open **tuldMi Preview** and choose **Unlock visits**. Use Android’s device credential prompt. **Download model** fetches Whisper Tiny English (about 75 MiB). Keep the app open until **Ready offline**. The phone needs a connection for this step. Leave enough free space for the model and recordings.
3. Turn on airplane mode and confirm Wi-Fi is off. Tap **New visit**, confirm consent and allow microphone and notification access. If denied, restore permissions in Android settings and try again. Wait for **Recording** and the ongoing notification before speaking. Only the phone microphone is used.
4. Say “This is a practice visit. The group chose Thursday at two for a budget review.” Pause from the notification. Say a different phrase during the pause. Unlock, resume in the app and say “The follow-up task is to bring a blank calendar.” Lock the phone, speak again, then stop from the notification. The elapsed clock includes pauses.
5. Unlock and wait for processing. Queued clips need the model. Reopen and unlock to resume a backlog, or use **Retry failed transcripts**. Search for “Thursday”, open the visit and play the clips. Check the words, times, pause and ending against the script. An interrupted visit may be incomplete.
6. Choose **Copy whole visit**. Timestamps are offsets from the start. **Plain text without timestamps** omits times and speaker labels. The app flags the clip as sensitive, but the keyboard, clipboard history or other apps may retain it. Paste only into an approved tool and clear the clipboard. Deleting a visit cannot recall copies.
7. For a synthetic notes exercise, ask the approved tool to list the agreed actions and next appointment using only the supplied transcript, flagging uncertainty. Check each claim and omission against the audio. Never infer identities from the unknown-speaker label. Nothing is submitted automatically.
8. Use **Delete visit** to remove its audio, transcript and any pending work. The default seven-day retention can be changed to one day, 30 days or forever. Cleanup runs during local processing, unlock and retention changes. Unfinished or failed jobs are protected from automatic expiration.

## Known limits

- The preview has no call capture, speaker identification, remote processing, account sync or AI integration. Model mistakes and duplicate words at long-utterance boundaries are possible. Search runs over decrypted history in memory.
- The microphone service is independent of the screen. The lock button and leaving the app protect the visit interface. They do **not** stop recording. Use Stop in the app or notification. A killed process never restarts capture automatically. Speech still in memory can be lost, up to one 30-second segment plus input buffering.
- The app encrypts the contents of visits, audio and transcript rows before SQLite writes them. IDs, relationships, queue states, lengths and access patterns are visible. The model is public. Device authentication gates the interface separately from the Keystore-wrapped data key so recording and processing can continue while locked. A compromised OS or app process, a malicious keyboard and an unlocked device are outside this protection. Losing the key can make the data unrecoverable.
- Backup and transfer exclusions, clipboard behavior, physical microphone reliability, power consumption, database inspection and upgrade preservation still require device tests. No compliance claim is made.

See the [build instructions](BUILD.md) and [phone test record](PHONE-TEST.md).
