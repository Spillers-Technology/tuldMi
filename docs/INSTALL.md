---
title: Install and first run
---

# Install and first run

For Android, [download the alpha APK and set up offline transcription](android.html). The steps below cover the desktop apps.

tuldMi runs on **Windows 11 (x64)** and, as a preview, on **macOS 15.4 or later on Apple Silicon and Intel**.
Windows 10 is unverified: it should work, but it hasn't been tested.
For the Debian 12 x64 source preview, see [Linux](#linux).

On a Mac, skip to [macOS](#macos); the setup steps and everyday use are the same.

## Before upgrading an existing desktop library

The next desktop release converts local history on first open. Quit older versions and the
assistant helper, protect a backup and leave space for a second database. See
[upgrading and keeping access](PRIVACY.md#upgrading-and-keeping-access) before changing
accounts or moving a library.

## 1. Download

Get `tuldMi_<version>_x64-setup.exe` and its `.sha256` file from the
[latest release](https://github.com/Spillers-Technology/tuldMi/releases/latest). The installer is about 7 MB:
it does not include a transcription model. You choose and download one during setup.

## 2. Verify it (optional, recommended)

The installer, the app and the uninstaller are Authenticode-signed (`CN=Joseph Spillers`, Azure
Artifact Signing, RFC 3161 timestamped). In PowerShell, from your Downloads folder:

```powershell
Get-AuthenticodeSignature .\tuldMi_*_x64-setup.exe | Format-List Status, SignerCertificate
(Get-FileHash .\tuldMi_*_x64-setup.exe -Algorithm SHA256).Hash
```

`Status` should be `Valid`, and the hash should match the published `.sha256` file.

Because tuldMi is a new publisher, Windows SmartScreen may still show a reputation prompt for the
first downloads. A valid signature from the publisher above is the thing to check.

## 3. Install

Run the installer. It installs for your user account only and does not need administrator
rights.

## 4. Set it up

The first launch walks you through seven short steps:

1. **Welcome**: what tuldMi does.
2. **What's captured**: your microphone is **Me**; whatever your computer plays (for example the
   other side of a call) is **Remote**. Only speech is kept.
3. **Privacy & storage**: where your data lives, and how long audio is kept (don't keep, 7 days,
   30 days or forever; transcripts are kept until you delete them).
4. **Consent**: recording conversations is regulated. You confirm that you are responsible for
   the consent laws and workplace policies that apply to you.
5. **Devices**: pick a microphone and an output device, with a live level test. Nothing is
   stored during the test.
6. **Transcription**: choose a model to download (74 MB to 547 MB; `base.en`, 141 MB, is the
   recommended default). This is the only network request tuldMi makes, and the file is checked
   against its SHA-256 hash. Capture works while the model downloads; speech waits in a queue.
7. **Ready**.

## macOS

1. Download the disk image and its matching `.sha256` file. On Apple Silicon, use
   `tuldMi_<version>_aarch64.dmg` from the [latest release](https://github.com/Spillers-Technology/tuldMi/releases/latest).
   On Intel, use `tuldMi_<version>_x64.dmg` from the separate
   [Intel preview](https://github.com/Spillers-Technology/tuldMi/releases/tag/intel-preview-0.7.0-20261205).
   From your Downloads folder, `shasum -a 256 -c tuldMi_*.dmg.sha256` should print `OK`.
2. Open the disk image and drag **tuldMi** to **Applications**.
3. The app is ad-hoc signed but **not notarized** yet (no Apple Developer ID), so the first open is
   blocked: open tuldMi once, dismiss the warning, then go to **System Settings → Privacy &
   Security** and choose **Open Anyway**.
4. Setup is the same seven steps as above. During the device test macOS asks twice:
   - **Microphone**, for Me.
   - **System Audio Recording**, for Remote. tuldMi captures every app's sound through a Core
     Audio tap, whichever speakers or headphones you use, so there is no output device to pick.

   If you deny either one, macOS sends silence instead of an error and the level meter stays flat.
   Turn it on later in System Settings → Privacy & Security → **Microphone** or **Screen & System
   Audio Recording**.
5. Because each build is ad-hoc signed, macOS treats an updated tuldMi as a new app and asks for
   both permissions again.

On a Mac, tuldMi lives in the **menu bar**, the shortcuts use **⌘** where Windows uses Ctrl (pause:
**⌥⌘`**, because macOS uses ⌘⇧` to cycle windows; search: **⌘K**), and **Quit tuldMi** is in the menu bar menu or **⌘Q**. Closing the window
with the red button keeps it listening; click the Dock icon to bring the window back.

## Linux

The Linux preview is available as source for **Debian 12 x86-64**. Build your own
`.deb` from a checkout containing `scripts/linux-deb.sh`. The default package uses
Vulkan for local transcription on compatible GPUs and falls back to the CPU.
It includes the speaker worker and optional MCP helper.

Use a desktop session with an unlocked Secret Service keyring such as GNOME Keyring,
and either PipeWire with `pipewire-pulse` or PulseAudio. Run `pactl info` as your
desktop user to check the audio server. The app needs the microphone input and the
monitor of the output you want to record.

With Node 22, npm and a stable Rust toolchain installed, run these commands from the
repository root. Use a normal user for the build and for tuldMi.

```sh
sudo apt install build-essential pkg-config cmake clang llvm libclang-dev libssl-dev \
  libopus-dev libdbus-1-dev libwebkit2gtk-4.1-dev libgtk-3-dev \
  libayatana-appindicator3-dev librsvg2-dev libxdo-dev bzip2 curl libvulkan-dev glslc
npm ci
bash scripts/linux-deb.sh
ls target/release/bundle/deb/*.deb
```

The build fetches [verified Vulkan headers](GPU.md#linux-build-and-validation) when needed.
For a CPU-only package, use `bash scripts/linux-deb.sh --cpu-only`. You can omit
`libvulkan-dev` and `glslc` in that case. Both builds use the same output filename.
Install the resulting package with `sudo apt install ./target/release/bundle/deb/*.deb`
when the folder contains just that one package. Start **tuldMi** from the app menu.
In setup, check that **Me** responds to your microphone and **Remote** to playback
through the selected speakers or headphones. After a local transcription, check
**Settings → Transcription → Engine status** for Vulkan or CPU. To force CPU processing,
quit the running app and start it with `TULDMI_FORCE_CPU=1 tuldmi`.

**Minimize to keep recording. Close to quit.** The window title shows recording status.
The pause shortcut works inside the app. For a desktop-wide pause action, bind
`tuldmi --pause` in your desktop's shortcut settings. This command only pauses.
The default data directory is `~/.local/share/com.spillerstech.tuldmi/`.
Removing the package leaves that directory and your keyring item in place.

## Everyday use

- On Windows and macOS, tuldMi lives in the **system tray or menu bar**. The icon shows whether it is recording, paused, or has a
  device problem.
- **Pause** from the main window. On Windows and macOS you can also use the tray or global shortcut (**Ctrl+Shift+`** on Windows, **⌥⌘`** on a Mac). Paused means
  the devices are closed and nothing is captured.
- **On Windows and macOS, closing the window keeps tuldMi listening.** The first time, it tells you so and offers to
  pause. Use **Quit tuldMi** in the tray menu to stop it completely.
- **Search** with **Ctrl+K** or **/**. Filter by Me or Remote and by date, then jump straight to the
  moment.
- **Export** to Markdown or JSON, or delete one conversation, its audio, or everything, from
  Settings → Privacy & data.

## Removing tuldMi

Uninstall it from Windows Settings → Apps (on a Mac, quit it and move it to the Trash). Your data
lives in `%APPDATA%\com.spillerstech.tuldmi\` on Windows and
`~/Library/Application Support/com.spillerstech.tuldmi/` on macOS. Settings → Privacy & data → *Delete all history* removes
local transcripts and recordings while keeping your settings and downloaded models.
After uninstalling, deleting the data folder also removes the local key file. On macOS the
Keychain item (`com.spillerstech.tuldmi.history.v1`) can remain. Removing a key can make
backups unreadable. Export any history you want to keep before deleting files or keys.
