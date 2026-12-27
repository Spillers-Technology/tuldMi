# tuldMi phone apps

The iPhone app and Android app share the visit interface in `mobile/web`, the Rust audio pipeline in `crates/engine`, and the encrypted desktop transfer in `crates/phone-link`. Android uses Kotlin, a microphone foreground service, and its existing encrypted visit database. iOS uses Swift, AVAudioEngine, and a protected visit library with a Keychain-held key.

On iPhone, a call can interrupt the microphone. tuldMi saves completed clips and pauses the visit. After the call, reopen tuldMi and tap **Resume** to continue the same visit.

## Send a visit to your desktop

1. Connect your phone and desktop to the same Wi-Fi. In tuldMi on the desktop, go to **Settings → Phone transfer** and choose **Create pairing code**.
2. Open a finished visit on your phone and tap **Send to desktop**. Scan the code on the desktop. Allow camera access and, on iPhone, local network access when prompted.
3. Wait until both apps confirm receipt. The visit’s audio clips appear in the desktop library at their original times. Set a downloaded local transcription model to make their text searchable. The original visit stays on your phone.

A pairing code is valid for five minutes and accepts one visit. The transfer uses TLS over the local network. The audio and timestamps travel over that connection. Visit text is generated again on the desktop. A retry with a new code keeps the original visit ID, so clips aren’t duplicated.

## Build and verify

The **Mobile native builds** workflow compiles a simulator build on a standard GitHub-hosted macOS runner and an Android debug APK on Ubuntu. The **iPhone device archive** workflow produces an unsigned ARM64 archive for local signing. Installation on a connected iPhone needs Developer Mode, an Apple development certificate, and a provisioning profile that covers the app and device.

On a macOS build host with Xcode and XcodeGen, run `npm ci` and `bash ios/prepare.sh`. Build the native static library using `cargo build --locked --release --manifest-path ios/native/Cargo.toml --target aarch64-apple-ios`. Set `TULDMI_NATIVE_LIBRARY` in the generated project to the absolute path to that library. Select the development team and run the generated `TuldMiPhone` scheme on the iPhone. For the simulator use `aarch64-apple-ios-sim` for the library instead.

Acceptance on each phone uses the same known spoken visit. Start recording, lock the phone, speak the phrase, unlock, stop, and verify an offline transcript. Search for the phrase, replay a clip, check the copied transcript, and reopen the app after reboot. Send the same visit twice with separate QR codes and check the desktop for the original clip times, a single import, and a searchable local transcript after reopening. Verify Android’s existing signing identity and history before upgrading its public APK.
