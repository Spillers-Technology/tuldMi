---
title: Desktop updates
---

# Desktop updates

The published desktop release is **v0.8.0**. It does not check for or install updates in the background. A fresh install stays manual, and opening the app makes no update request.

In the desktop preview, **Settings → Updates → Check now** opens the download section in your browser. The site and any release links you follow receive ordinary browser connection details. You choose when to visit.

To update, use the [official releases page](https://github.com/Spillers-Technology/tuldMi/releases) and follow the matching [install instructions](INSTALL.md). Check the release tag, operating system, CPU/GPU variant and installer signature before running a package. Windows CPU and Vulkan installers are separate. macOS packages are currently ad-hoc signed and not notarized; installation remains user-assisted. On Linux, follow the instructions for the package you built and keep updates under your package manager's control.

The signed background update feed and unattended installation are not available. Do not treat a candidate preview or an unverified download as a release. Each app is updated independently; updating tuldMi does not update rsRewind.
