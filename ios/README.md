# tuldMi phone apps

The iPhone app and Android app share the visit interface in `mobile/web`, the Rust audio pipeline in `crates/engine`, and the encrypted desktop transfer in `crates/phone-link`. Android uses Kotlin, a microphone foreground service, and its existing encrypted visit database. iOS uses Swift, AVAudioEngine, and a protected visit library with a Keychain-held key.

A call can interrupt the microphone. tuldMi saves completed clips and pauses the visit. By default it resumes the same visit when the system signals that the microphone can return. Turn off **Auto-resume after interruptions** to resume by hand. If the OS ends the app process or automatic resume is unavailable, reopen tuldMi and tap **Resume**.

Choose a microphone before starting a visit. To switch inputs within the same visit, pause, choose another microphone, and resume. While recording, tuldMi shows the microphone it is using. If a selected input is unavailable, reconnect it or choose another input.

**Test microphone inputs** checks the phone and a headset on iOS 26.2 or Android 12 and later. It can also test a USB or Lightning receiver that exposes audio channels to the OS. Select the source and start the 15-second test with everyone's consent. Speak near each microphone in turn, then overlap briefly. Replay both feeds separately. In receiver mode you can label the channels with the participants' names for the test. Receivers with one or two identical feeds are identified in the test. Closing it discards its audio. Normal visits record from one input at a time.

Open a finished visit and choose **Upgrade whole visit** to reprocess all its saved speech with Small or Large v3 Turbo. The existing transcript stays available until the replacement is complete. The separate queue saves progress after each clip and estimates remaining processing time after it measures the first clip. Use **Pause upgrades** if you need to stop the queue. Charging-only jobs wait for power, and the phone schedules background processing when resources permit.

## Send a visit to your desktop

1. Connect your phone and desktop to the same Wi-Fi. In tuldMi on the desktop, go to **Settings → Phone transfer** and choose **Create pairing code**.
2. Open a finished visit on your phone and tap **Send to desktop**. Scan the code on the desktop. Allow camera access and, on iPhone, local network access when prompted.
3. Wait until both apps confirm receipt. The visit’s audio clips appear in the desktop library at their original times. Set a downloaded local transcription model to make their text searchable. The original visit stays on your phone.

A pairing code is valid for five minutes and accepts one visit. The transfer uses TLS over the local network. The audio and timestamps travel over that connection. Visit text is generated again on the desktop. A retry with a new code keeps the original visit ID, so clips aren’t duplicated.

## Build and verify

The **Mobile native builds** workflow compiles a simulator build on a standard GitHub-hosted macOS runner and an Android debug APK on Ubuntu. The **iPhone device archive** workflow produces an unsigned ARM64 archive for local signing. Installation on a connected iPhone needs Developer Mode, an Apple development certificate, and a provisioning profile that covers the app and device.

On a macOS build host with Xcode 26.2 or later and XcodeGen, run `npm ci` and `bash ios/prepare.sh`. Build the native static library using `cargo build --locked --release --manifest-path ios/native/Cargo.toml --target aarch64-apple-ios`. Set `TULDMI_NATIVE_LIBRARY` in the generated project to the absolute path to that library. Select the development team and run the generated `TuldMiPhone` scheme on the iPhone. For the simulator use `aarch64-apple-ios-sim` for the library instead.

Acceptance on each phone uses the same known spoken visit. Start recording, lock the phone, speak the phrase, unlock, stop, and verify an offline transcript. Search for the phrase, replay a clip, check the copied transcript, and reopen the app after reboot. Send the same visit twice with separate QR codes and check the desktop for the original clip times, a single import, and a searchable local transcript after reopening. Verify Android’s existing signing identity and history before upgrading its public APK.
