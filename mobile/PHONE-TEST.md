# Android physical acceptance record

**Pending.** Run only with fictional speech and a consenting tester. Keep identifying details, actual recordings, transcripts and device serial numbers out of reports. Use the [preview guide](README.md) for the short workflow.

Record the exact source commit, APK SHA-256, certificate SHA-256, package/build, phone model, Android version, WebView version, available storage, battery mode, ambient conditions and test date. Mark each result pass, fail or untested and describe any gaps.

| Check | Evidence to record |
| --- | --- |
| Installation and upgrade | Launch, unlock, create a fictional visit, install a higher version code signed by the same key, check that the visit still plays and is searchable |
| Permissions | Deny mic and notification access separately, disable the notification channel, revoke mic while running, verify idle or interrupted state and truthful controls |
| Thirty minutes offline | Provision Tiny English, disconnect all networks, use a timed fictional phrase each minute, background and lock for at least 30 minutes, confirm visible notification, pause and stop from notification, check timestamps, silence rejection, missing phrases, last flush and replay |
| Performance | Start/end battery percentage, charging state, thermal status at 0/10/20/30 minutes, model load and first transcript latency, queued count at each checkpoint and time to drain after Stop |
| Lifecycle | Rotate, switch apps, interrupt with another microphone user, simulate low storage, terminate the test process, relaunch and reboot. Verify queue recovery, interrupted label, no unrequested recording and no hidden playback |
| Authentication | Cancel unlock, background and relaunch, check recent-app previews, lock during playback, verify blocked history, playback and copy, check notification Pause/Stop while locked |
| Storage and network | On a disposable test build inspect database, journals, temp files, backups, transfer, logs and clipboard for synthetic sentinels. Verify key loss fails closed, no silent uploads and no network needed after provisioning |
| Retention and deletion | Keep pending/failed visits across expiry, expire a completed visit, delete during inference, verify no restored text or audio after relaunch |
| Handoff | Search, replay, timestamped and plain copy, verify the approved synthetic AI draft and omissions by hand. Record reviewer result without note content |

Run the Android instrumentation suite on the authorized test device as a separate check. Automated host tests cannot establish any of the phone results above.
