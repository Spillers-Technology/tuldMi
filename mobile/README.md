# tuldMi for Android · Alpha

Record a conversation on your phone, search the transcript and replay the moment you want to hear again. English transcription works offline after a one-time download.

## Your first recording

1. Install the [signed APK](https://spillerstech.us/tuldMi/android.html) on an ARM64 phone running Android 10 or newer. Set a screen lock and update Android System WebView.
2. Open **tuldMi Preview** and tap **Unlock visits**. Use your phone’s screen lock to unlock the app.
3. Tap **Download model** to get Whisper Tiny English (about 75 MiB). Keep the app open until you see **Ready offline**.
4. Tap **New visit**, confirm everyone agrees to be recorded and allow microphone access and notifications. When you see **Recording**, the phone’s microphone is active. You can pause or stop from the notification, even with the screen locked.
5. Tap **Stop visit**. Once transcription finishes, search for a word you remember and open the visit to replay a clip. If a transcript is still queued, reopen and unlock the app to resume processing. Use **Retry failed transcripts** for any that failed.
6. Choose **Copy whole visit** to paste the transcript into your notes. Timestamps show the time since the start of the visit, including pauses. Choose **Plain text without timestamps** to leave out timestamps and speaker labels.

## Managing visits

Visits stay on your phone for seven days by default. You can choose one day, 30 days or **Until deleted**. Cleanup runs during local processing, when you unlock the app and when you change this setting. Visits with unfinished or failed transcripts stay until processing finishes or you delete them.

**Delete visit** removes the audio, transcript and any pending work. Copies you’ve pasted elsewhere stay there. To keep your history when upgrading, install the new APK over the existing app using the same package and signing certificate. Uninstalling removes local history.

## Known limits

- The alpha has no call capture, speaker identification, remote processing, account sync or AI integration. Model mistakes and duplicate words at long-utterance boundaries are possible. Search runs over decrypted history in memory.
- The microphone service is independent of the screen. The lock button and leaving the app protect the visit interface. They do **not** stop recording. Use Stop in the app or notification. A killed process never restarts capture automatically. Speech still in memory can be lost, up to one 30-second segment plus input buffering.
- The app encrypts the contents of visits, audio and transcript rows before SQLite writes them. IDs, relationships, queue states, lengths and access patterns are visible. The model is public. Device authentication gates the interface separately from the Keystore-wrapped data key so recording and processing can continue while locked. A compromised OS or app process, a malicious keyboard and an unlocked device are outside this protection. New installations create the wrapped key in the same transaction as the visit tables. Losing the key or the wrapped copy makes existing visits unreadable. The app stops instead of creating a replacement.
- Backup and transfer exclusions, clipboard behavior, physical microphone reliability, power consumption, database inspection and upgrade preservation still require device tests.

See the [build instructions](BUILD.md), [phone test record](PHONE-TEST.md) and [alpha milestones](https://github.com/Spillers-Technology/tuldMi/issues/32).
