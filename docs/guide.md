---
title: tuldMi documentation
---

# tuldMi documentation

tuldMi is a local-first ambient audio memory for Windows and (preview) macOS on Intel and Apple Silicon. It listens to the microphone and system
audio you allow, keeps only the speech, transcribes it on your computer, and gives you a
searchable, playable timeline of what was said.

## Using tuldMi

- [Android downloads and setup](android.html) for ARM64 phones running Android 10 or newer.
- [Mac Phone Link and iPhone developer archive](phone-link.html).
- [Install and first run](INSTALL.md): download, verify the signature, and the seven-step setup.
- [Privacy](PRIVACY.md): what is captured, where it is stored, what never leaves your computer,
  and how to back up your library before upgrading.
- [Replay a conversation beside rsRewind](replay.md) with the optional preview for Apple Silicon and Intel Macs. Follow the synthetic support call and check both preview builds. The 0.8.0 downloads lack this feature.
- [Desktop updates](updates.md): current manual install guidance and signing limits.
- [Models and licenses](MODELS.md): the bundled voice-activity model and the transcription models
  you can download, with sizes, languages and SHA-256 hashes.

## Under the hood

- [Architecture](ARCHITECTURE.md): the capture → speech detection → Opus → transcription →
  search pipeline, threads, time handling and tests.
- [IPC contract](IPC.md): the commands and events between the interface and the engine.
- [Frontend](FRONTEND.md): the React interface, design tokens and motion.

## Elsewhere

- [Releases and downloads](https://github.com/Spillers-Technology/tuldMi/releases)
- [Changelog](https://github.com/Spillers-Technology/tuldMi/blob/main/CHANGELOG.md)
- [Contributing](https://github.com/Spillers-Technology/tuldMi/blob/main/CONTRIBUTING.md)
- [Third-party notices](https://github.com/Spillers-Technology/tuldMi/blob/main/THIRD_PARTY_NOTICES.md)
