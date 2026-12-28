---
title: Desktop updates
---

# Desktop updates

The Windows installers and universal Mac ZIP are **v0.8.0**. The [Mac replay preview](replay.md#check-the-matching-builds) is **v0.9.0** with separate downloads for Apple Silicon and Intel. Updates stay manual on both versions. Opening the app makes no update request.

In the 0.9.0 preview, **Settings → Updates → Check now** opens the download section in your browser. The site and any release links you follow receive ordinary browser connection details. You choose when to visit.

The [latest Mac previews](replay.md#check-the-matching-builds) have separate downloads for Apple Silicon and Intel. For Windows, choose the [signed 0.8.0 installers](https://github.com/Spillers-Technology/tuldMi/releases/tag/v0.8.0).

To update, use the [official releases page](https://github.com/Spillers-Technology/tuldMi/releases) and follow the matching [install instructions](INSTALL.md). Check the release tag, operating system, CPU/GPU variant and installer signature before running a package. Windows CPU and Vulkan installers are separate. macOS packages are currently ad-hoc signed and not notarized; installation remains user-assisted. On Linux, follow the instructions for the package you built and keep updates under your package manager's control.

The signed background update feed and unattended installation are not available. Do not treat a candidate preview or an unverified download as a release. Each app is updated independently; updating tuldMi does not update rsRewind.
