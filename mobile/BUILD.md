# Build and sign the Android preview

Use a full checkout on a Linux x86-64 builder. For this project use a capacity-checked HomeLab_ac worker. The Android Tauri application has its own Cargo workspace, imports the existing engine by path and uses the root npm lockfile. The small mobile package supplies the working directory for Gradle’s Tauri callback. Keep generated projects, build outputs, signing material and model downloads outside source control.

## Toolchain

- Debian 12, JDK 17, Node 22.22.0 with npm 10.9.4, Rust 1.101.0, CMake 3.25, Clang libraries 14 and GNU build tools. Install libasound2-dev and pkg-config for the Linux engine tests. Set `LIBCLANG_PATH` if libclang is outside /usr/lib/llvm-14/lib.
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

The script generates the Android project under `mobile/src-tauri/gen/android`, applies the manifest, Kotlin, model and test sources, and builds the ARM64 release variant. Edit the tracked overlays only. Start from a fresh checkout when upgrading the CLI. The preview uses package `us.spillerstech.tuldmi`. Increase `bundle.android.versionCode` and the version in the mobile Tauri configuration for an upgrade.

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

The fixture is synthetic. The model URL, size and SHA-256 come from the desktop catalog in `crates/engine/src/models.rs`. The Kotlin unit tests cover lifecycle commands and transcript formatting. Instrumented tests exercise Android Keystore, permissions, recovery, deletion, Silero and Opus in a disposable test directory. Run them on authorized hardware in addition to the [phone checklist](PHONE-TEST.md).

## Signing

Use the project’s dedicated preview certificate. Keep the encrypted PKCS#12 file and its password outside the repository and outside the build environment. In a separate trusted signing environment use Android Build Tools 37.0.0. Supply the password on stdin or through the signing system’s secret file. Keep the same key for updates.

```sh
mobile/check-apk.sh "$UNSIGNED_APK" --unsigned
"$ANDROID_HOME/build-tools/37.0.0/apksigner" sign --ks "$PREVIEW_KEYSTORE" \
  --ks-key-alias tuldmi-preview --ks-pass stdin --out "$SIGNED_APK" "$UNSIGNED_APK"
mobile/check-apk.sh "$SIGNED_APK"
```

Compare the printed signer fingerprint with the previous handoff. Record the exact commit, APK digest, test outcomes and limitations. A signature verifies the artifact’s provenance. Hardware, privacy and organizational gates remain separate.
