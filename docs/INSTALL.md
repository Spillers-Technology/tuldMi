---
title: Install and first run
---

# Install and first run

For Android, see the [current signed APK and phone setup instructions](android.html). For iPhone, see the [developer archive](phone-link.html#iphone).

tuldMi runs on **Windows 11 (x64 with AVX2)** and, as a preview, on **macOS 15.4 or later on Apple Silicon and Intel**.
Windows 10 is unverified: it should work, but it hasn't been tested.
For the Debian 12 x64 source preview, see [Linux](#linux).

On a Mac, skip to [macOS](#macos); the setup steps and everyday use are the same.

For **local replay with rsRewind**, choose the preview pair for [Apple Silicon (M-series)](replay.md#apple-silicon) or [Intel Macs](replay.md#intel). Check that both releases and checksums are available before changing either app. The Windows installers and universal Mac ZIP on this page are 0.8.0.

## Before upgrading an existing desktop library

**Moving from 0.7.0?** First quit tuldMi and its assistants and make a protected backup of the entire closed library. Keep your original Mac login and Keychain available. Verify search and playback before removing your backup.

Desktop 0.8.0 and later convert older unencrypted local history on first open. Leave space for a second database and the largest recording. See
[upgrading and keeping access](PRIVACY.md#upgrading-and-keeping-access) before changing
accounts or moving a library.

## Windows

[Windows 0.8.0](https://github.com/Spillers-Technology/tuldMi/releases/tag/v0.8.0) includes Phone Link and encrypts local history under your Windows sign-in.
**Upgrading?** [Back up your closed library](#before-upgrading-an-existing-desktop-library) first.
Install over the previous version using the same Windows account.

Both Windows installers need an **AVX2-capable processor** for local transcription.
In a VM, check that the guest can use AVX2. AVX-512 is unnecessary.

| Download for Windows 11 x64 | Choose this installer if… | Verify |
|---|---|---|
| [CPU installer](https://github.com/Spillers-Technology/tuldMi/releases/download/v0.8.0/tuldMi_0.8.0_x64-cpu-setup.exe) | You’re unsure which GPU you have, use a VM, or don’t have a Vulkan driver. | [CPU checksum](https://github.com/Spillers-Technology/tuldMi/releases/download/v0.8.0/tuldMi_0.8.0_x64-cpu-setup.exe.sha256) |
| [Vulkan installer](https://github.com/Spillers-Technology/tuldMi/releases/download/v0.8.0/tuldMi_0.8.0_x64-vulkan-setup.exe) | Your graphics driver provides Vulkan and you want GPU transcription. | [Vulkan checksum](https://github.com/Spillers-Technology/tuldMi/releases/download/v0.8.0/tuldMi_0.8.0_x64-vulkan-setup.exe.sha256) |

The Vulkan app needs `vulkan-1.dll` at startup, even for CPU fallback. If the loader is missing,
use the CPU installer. Both versions download your chosen transcription model during setup.

If you use Phone Link and [AI assistants](mcp.md), review your sharing settings before
importing visits. “Me” includes everyone audible on a single microphone, including a
single-input phone visit. Mixed two-input visits also require Remote access. Audio
sharing is a separate permission.

### Verify the installer

The installer, the app, the bundled helpers and the uninstaller are Authenticode-signed (`CN=Joseph Spillers`, Azure
Artifact Signing, RFC 3161 timestamped). In PowerShell, from your Downloads folder:

```powershell
# For the Vulkan installer, replace cpu with vulkan.
$file = ".\tuldMi_0.8.0_x64-cpu-setup.exe"
Get-AuthenticodeSignature -FilePath $file | Format-List Status, SignerCertificate, TimeStamperCertificate
(Get-FileHash -Path $file -Algorithm SHA256).Hash
```

`Status` should be `Valid`, and the hash should match the published `.sha256` file.

Because tuldMi is a new publisher, Windows SmartScreen may still show a reputation prompt for the
first downloads. A valid signature from the publisher above is the thing to check.

### Install

Run the installer. It installs for your user account only and does not need administrator
rights.

### Set it up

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

1. Download the [universal Mac ZIP and checksum](phone-link.html#mac) for Intel or Apple Silicon.
   In your Downloads folder, run `shasum -a 256 -c tuldMi-macos-0.8.0-universal.zip.sha256` and check for `OK`.
2. Unzip the archive and drag **tuldMi** to **Applications**.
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
It includes the speaker worker and [built-in MCP command](mcp.md).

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
