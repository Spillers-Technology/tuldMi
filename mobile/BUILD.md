# Build and sign the Android preview

Use a full checkout on a Linux x86-64 builder. For this project use a capacity-checked HomeLab_ac worker. The Android Tauri application has its own Cargo workspace, imports the existing engine by path and uses the root npm lockfile. The small mobile package supplies the working directory for Gradle’s Tauri callback. Keep generated projects, build outputs, signing material and model downloads outside source control.

## Toolchain

- Debian 12, JDK 17, Node 22.22.0 with npm 10.9.4, Rust 1.101.0, CMake 3.25, Clang libraries 14 and GNU build tools. Linux engine tests use libasound2-dev, libssl-dev, libdbus-1-dev, pkg-config and an unlocked Secret Service session. Use a disposable keyring for test libraries. Set `LIBCLANG_PATH` if libclang is outside /usr/lib/llvm-14/lib.
- Android command-line tools 11076708, SDK 37.0 and 36, NDK 27.2.12479018. Set `ANDROID_HOME` and `JAVA_HOME` and put sdkmanager on PATH. Review SDK licenses on the builder.
- The npm lock pins the Tauri CLI. The generated project uses Gradle 9.6.1, Android Gradle Plugin 9.3.1 and Kotlin plugin 2.2.10. The mobile Rust lock pins Tauri 2.12.5. Never substitute a desktop GPU feature or sidecar.

From the repository root on the worker, run

```sh
rustup toolchain install 1.101.0 --profile minimal --target aarch64-linux-android
sdkmanager 'platform-tools' 'platforms;android-36' 'platforms;android-37.0' \
  'build-tools;36.0.0' 'build-tools;37.0.0' 'ndk;27.2.12479018'
npm ci
npm run android:test
npm run android:apk
```

The script generates the Android project under `mobile/src-tauri/gen/android`, applies the manifest, Kotlin, model and test sources, and builds the ARM64 release variant. Edit the tracked overlays only. Start from a fresh checkout when upgrading the CLI. The Phone Link release is `0.3.0` with Android `versionCode` 3 and package `us.spillerstech.tuldmi.phonelink`. Keep the Cargo package version aligned. Android treats this as a separate app from the earlier preview packages, so each app keeps its own history.

## Tests

```sh
npm test -- --maxWorkers=2
(
  source mobile/env.sh
  cd mobile/src-tauri/gen/android
  ./gradlew :app:testArm64DebugUnitTest :app:compileArm64DebugAndroidTestKotlin -x :app:rustBuildArm64Debug
)
RUSTUP_TOOLCHAIN=1.101.0 LIBCLANG_PATH=/usr/lib/llvm-14/lib cargo test --locked -p tuldmi-engine
# After supplying a verified copy of the same tiny.en model on the builder
RUSTUP_TOOLCHAIN=1.101.0 LIBCLANG_PATH=/usr/lib/llvm-14/lib TULDMI_TEST_MODEL=/path/to/ggml-tiny.en.bin \
  cargo test --locked -p tuldmi-engine --test visit -- --include-ignored
```

The fixture is synthetic. The model URL, size and SHA-256 come from the desktop catalog in `crates/engine/src/models.rs`. The Kotlin unit tests cover lifecycle commands and transcript formatting. Instrumented tests exercise Android Keystore, permissions, recovery, deletion, Silero and Opus in a disposable test directory. The helper below runs the generated native suite on one explicitly selected connected device; it installs the instrumented test APK and test app, so use a disposable authorized phone:

```sh
mobile/test-android-device.sh "$ANDROID_SERIAL"
```

Do not treat compilation of androidTest sources as execution of these checks. Record the Gradle result and device Android version in the [phone checklist](PHONE-TEST.md).

### Run instrumentation on an x86_64 emulator

On the Linux builder, install the x86_64 Rust target and build the debug APK. Start a disposable Android 10 or newer AVD with an x86_64 system image and make it the only online device visible to the builder’s `adb`. Wait for Android to finish booting, then replace the example serial below with the one shown by `adb devices`.

```sh
rustup target add --toolchain 1.101.0 x86_64-linux-android
TULDMI_ANDROID_TARGET=x86_64 npm run android:apk
ANDROID_SERIAL=emulator-5554
TULDMI_ANDROID_TARGET=x86_64 mobile/test-android-device.sh "$ANDROID_SERIAL"
```

The helper installs the debug app and test APK and runs the same Keystore, database and native audio tests. Record the emulator API level, revision and Gradle result. The [physical acceptance checks](PHONE-TEST.md) still require an authorized phone.

## Signing

Use the dedicated Phone Link signing certificate. Keep the encrypted PKCS#12 file and its password outside the repository and outside the build environment. In a separate trusted signing environment use Android Build Tools 37.0.0. Supply the password on stdin or through the signing system’s secret file. Keep the same key for updates.

```sh
mobile/check-apk.sh "$UNSIGNED_APK" --unsigned
"$ANDROID_HOME/build-tools/37.0.0/apksigner" sign --ks "$PREVIEW_KEYSTORE" \
  --ks-key-alias tuldmi-phone-link --ks-pass stdin --out "$SIGNED_APK" "$UNSIGNED_APK"
mobile/check-apk.sh "$SIGNED_APK"
```

Compare the printed signer fingerprint with the previous handoff. Record the exact commit, APK digest, test outcomes and limitations. A signature verifies the artifact’s provenance. Hardware, privacy and organizational gates remain separate.

## Signed upgrade check

Use the previous signed APK and the new signed APK with the same dedicated preview certificate. On a disposable authorized phone, install the old APK and create a synthetic visit in the app first. The script checks package, monotonic version code, artifact signer, installed version and installed signer. Its default is a dry run. With `--apply`, it uses `adb install -r` without uninstalling or clearing data, then verifies the installed version code. Open the app and verify the synthetic visit remains searchable and playable; the script cannot establish application-level data continuity itself.

```sh
mobile/verify-upgrade.sh "$ANDROID_SERIAL" "$OLD_SIGNED_APK" "$NEW_SIGNED_APK"
mobile/verify-upgrade.sh "$ANDROID_SERIAL" "$OLD_SIGNED_APK" "$NEW_SIGNED_APK" --apply
```

Keep both APKs and signing materials outside Git. A successful install only verifies package-manager compatibility; complete the manual visit check and record its result before calling the upgrade verified.
