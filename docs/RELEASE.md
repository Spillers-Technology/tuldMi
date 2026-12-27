# Releasing tuldMi

## Gate (all must hold before tagging)

1. `cargo test -p tuldmi-engine` green; the opt-in real-model test green with
   `TULDMI_TEST_MODEL` set to `ggml-tiny.en.bin`.
2. `cargo clippy --workspace --all-targets -- -D warnings` clean.
3. `npm run typecheck`, `npx vitest run`, `npm run build` clean.
4. Live pipeline check on real hardware (not just tests): install the built NSIS installer on
   Windows, complete onboarding, speak into the mic and play audio through speakers, confirm
   both appear as Me/Remote events, are transcribed, are searchable, and play back; pause from
   the tray and the shortcut; close and reopen the window; quit and relaunch — history intact.
   **macOS** (when the release includes it): the same on an Apple Silicon Mac with the CI disk
   image, plus Open Anyway, both permission prompts (Microphone, System Audio Recording), a denied
   permission (silent source, Settings hint) and granting it afterwards,
   ⌥⌘` and the menu bar menu, Dock reopen and ⌘Q. Record what was checked in
   `docs/dev-process.md`.
5. Screenshots refreshed in `docs/screenshots/` (light + dark).
6. `CHANGELOG.md` has the version's section; README limitations match reality.
7. A release-gate adversarial review (Codex Astra, review-only) of the diff since the last tag,
   findings adjudicated in `docs/dev-process.md`.

## Storage and timeline checks

Use a disposable OS account and fictional speech on each target. Upgrade a closed plaintext
library with queued, transcribed and expired events. Check search, replay, MCP permissions,
retention and restart. On a copy, interrupt conversion, reopen and verify the same records.
Check the database, journal and audio directory for the synthetic markers. Withhold the OS
key and verify that the app stops before capture and preserves the files. Test Keychain
access from the desktop and `tuldmi mcp` after an update. On Android, run the instrumented
VisitStore tests and follow the [phone checklist](../mobile/PHONE-TEST.md).
The [hosted Android workflow](../.github/workflows/android-emulator.yml) tests a
debug-signed APK pair on an isolated API 34 x86_64 emulator. Verify the release APK and
same-signer upgrade separately on ARM64.

The [desktop storage workflow](../.github/workflows/native-storage.yml) exercises each
OS key store. On hosted Macs the MCP protocol tests open a synthetic protected library
from a second process using the test executable's Keychain identity. Verify the installed
app in both desktop and MCP modes across updates on a signed-in Mac.

Open a long history, switch days, expand clips, jump from search and select a range
across the viewport. Confirm that older pages preserve position, live speech leaves the
reader in place, and End returns to the newest clip.

## Linux preview

Build the [Debian package](INSTALL.md#linux) on Debian 12 x86-64. For a debug package,
pass `--debug` to `scripts/linux-deb.sh` and look in `target/debug/bundle/deb/`.
The default package must link `libvulkan.so.1` and depend on `libvulkan1`. Run
[GPU validation](GPU.md#linux-build-and-validation) on a real Linux GPU. Save the package
before repeating with `--cpu-only`, which must omit the Vulkan link and loader dependency.
Inspect package dependencies and verify that the app, speaker worker,
classifier, labels, VAD model and license notices are present.

Use a disposable desktop session with its own audio server. With a virtual output and
a virtual microphone remapped from its monitor, make that mic the session default.
Run the following in the same session, substituting the virtual device names.

```sh
export RUSTUP_TOOLCHAIN=stable
export LIBCLANG_PATH="$(llvm-config --libdir)"
TULDMI_PULSE_TEST_SINK=simSpeaker TULDMI_PULSE_TEST_MIC=simMic \
  cargo test --locked -p tuldmi-engine --test linux_pulse captures_virtual -- --ignored
```

Repeat on PulseAudio and PipeWire-Pulse. In a disposable session only, set
`TULDMI_PULSE_DISPOSABLE=yes` and run the same command with the filter
`follows_virtual_default`. This changes the default to a new null output, restores the
original default, then removes the pinned null output and verifies capture fails closed.

With consent from everyone nearby, use a private session, low speaker volume and the
built-in mic as default for the physical test. Set
`TULDMI_PULSE_TEST_SINK` and `TULDMI_PULSE_TEST_MIC` to those real device names,
set `TULDMI_PULSE_CONSENT=yes` for this command only and replace `captures_virtual` with
`captures_physical`. It plays two short tones and checks for both frequencies in order in
memory on both paths. It prints frame counts only.

Before publishing, also check physical headphones, switching outputs and unplugging
pinned devices on a desktop. Verify pause,
minimize, close, playback and search on restart, including with a locked keyring.

## Build

The default macOS desktop build includes Metal. Its workflow checks framework linkage,
embedded shaders and real fixture inference when a Metal device is exposed. Before claiming
Mac performance, run `bash scripts/verify-macos-gpu.sh require-metal` on an Apple Silicon Mac
or dispatch the workflow with GPU hardware and `require_metal=true`; a no-device result is
explicitly unverified. The independent speaker worker remains CPU-only.

For both Windows variants, build from a clean target directory. The Windows CMake
toolchain pins Whisper to AVX2. Verify the CMake cache and Ninja compiler flags
before signing. Transcribe a known clip on an AVX2 machine without AVX-512 as
part of installation testing. A startup check alone misses CPU-specific faults
in the transcription code.

The default Windows desktop build includes Vulkan. Set up the Vulkan SDK and Ninja as described in
[GPU.md](GPU.md); the end user's GPU driver supplies the Vulkan loader. Use `-CpuOnly` for a
separate installer that does not require that loader.

```
npm ci
./scripts/release.ps1 -Sign      # or without -Sign for an unsigned local build
```

Output defaults to `C:\tuldmi-build\release\bundle\nsis\` (override `-TargetDir` or
`CARGO_TARGET_DIR`). The script preserves `tuldMi_<version>_x64-vulkan-setup.exe` or
`tuldMi_<version>_x64-cpu-setup.exe` and its `.sha256` (per-user install, no admin).

## Signing

`scripts/release.ps1 -Sign` builds and signs with Azure Artifact Signing (corporate-strategy
D-0047: account `jdspille`, profile `primary-profile`, East US). Tauri's `signCommand` calls
`scripts/sign-windows.ps1` for the app exe before it is packed, the uninstaller, and the
installer. Prerequisites: `az login` as an identity holding **Artifact Signing Certificate
Profile Signer** on the profile, the Windows SDK SignTool (10.0.22621+), and
`winget install -e --id Microsoft.Azure.ArtifactSigningClientTools`.

Tauri restores the unsigned build executable after bundling. The signed app is inside
the installer. Use `scripts/verify-windows-release.ps1 -Installer <installer.exe> -Install`
on a clean Windows account with `TULDMI_SIGN_EXPECTED_SUBJECT` set to the expected
certificate subject or exact `CN=...`. The check verifies the checksum and timestamped
signatures on the installer, uninstaller, app and speaker worker. It checks their expected
architectures and versions and exercises `tuldmi.exe mcp` over real pipes before and during
a desktop session. Run in a clean test account with no existing tuldMi profile. For the GPU
installer, install the Vulkan loader before this check. Confirm that the older
`tuldmi-mcp.exe` is absent after upgrading and reconnect clients using the [migration guide](mcp.md#connect-your-assistant).

### GitHub Actions signing

Configure the GitHub `release` environment with a required reviewer and deployment
refs limited to `main` and `v*` tags. Set its `SIGNING_ACCOUNT`, `SIGNING_PROFILE`,
`SIGNING_ENDPOINT` and `SIGNING_EXPECTED_SUBJECT` variables for the same account,
profile, regional endpoint and certificate subject used locally.

In Azure Cloud Shell (Bash), select the subscription containing `jdspille` and run
`bash scripts/setup-azure-signing.sh` from a trusted copy of the repository. The
script uses the repository's customized GitHub OIDC subject and grants the dedicated
Entra identity the signer role on `primary-profile`. Save its three printed IDs as
`AZURE_CLIENT_ID`, `AZURE_TENANT_ID` and `AZURE_SUBSCRIPTION_ID` secrets in the
GitHub `release` environment.

Dispatch the [Windows workflow](../.github/workflows/windows-library-preview.yml)
with `sign` enabled on `main`, a `v*` tag, or a candidate branch under `release/`
added by exact name to the environment for pre-tag acceptance. Review the commit
SHA before approving the `release` deployment. Remove the candidate branch from
the environment when its signing attempt is complete. Run the workflow twice at the
same reviewed commit, once with the default Vulkan settings and once with
`cpu_only=true`. The CPU executable must start without a Vulkan loader. The build runner compiles
and stages unsigned x64 executables. An unprivileged runner rehearses packaging
and installation before the protected job starts.
The protected runner uses OIDC to sign them and package the NSIS installer. A fresh
runner verifies and silently installs the package without Azure access. Use the
`tuldMi-Windows-x64-Vulkan-signed` and `tuldMi-Windows-x64-CPU-signed` artifacts
from successful verification jobs for release acceptance. Each contains an installer
and its SHA-256 file. Dispatch with signing disabled on an RC branch to rehearse
bundling and installation with the unsigned preview artifact.

The [signing rehearsal](https://github.com/Spillers-Technology/tuldMi/actions/runs/52142117804)
verified the original Windows helper with both the Flyw8t signing action and Tauri's
callback. Keep the callback for files generated inside NSIS packaging. Its metadata
excludes credentials other than the Azure CLI session established by OIDC.
The clients tested reject `AZURE_TOKEN_CREDENTIALS=AzureCliCredential` before
contacting Azure. Keep the variable unset during CI signing.

Run the Tauri signing callback under PowerShell 7 (`pwsh`) in CI. A nested Windows
PowerShell 5.1 process can inherit incompatible module paths and fail to load
`Get-AuthenticodeSignature` after a successful signature. The callback loads
`Microsoft.PowerShell.Security` from its own PowerShell installation before signing.
If verification fails, stop the job and check the callback log before retrying.
Always verify the installed files again on the separate test runner.

## Publish

Only with the operator's explicit go-ahead, to `github.com/Spillers-Technology/tuldMi`:

```
git tag -a v<version> -m "tuldMi v<version>"
git push origin v<version>
gh release create v<version> --prerelease --title "tuldMi v<version>" --notes-file <notes.md> <installer.exe> <installer.exe.sha256>
```

Publish as a prerelease, download the public asset, verify its SHA-256 and that it installs and
launches, then promote.

## Preview downloads

Use `shared-library-preview-<version>-<YYYYMMDD>` for a dated shared-library and desktop
prerelease. Use `intel-preview-<version>-<YYYYMMDD>` for an Intel-only prerelease. Both tag
formats keep the stable download channel and standard version gate intact. Publish a new dated
tag for a new build and keep previously published preview tags and assets intact.

Build each listed platform from the exact tagged source. The standard Apple Silicon workflow,
the hosted Intel preview workflow, and the Windows shared-library preview workflow provide
separate artifact evidence. Verify every uploaded checksum and report which install, launch,
inference, and hardware checks ran. A hosted run does not cover physical microphone and
system-audio permissions, native clipboard acceptance, or the live two-device workflow.
Include only verified platform assets. Label preview Windows installers as unsigned when
Authenticode checks report `NotSigned`, and keep signed installers on the stable channel.
Attach Mac disk images with their checksums and describe ad-hoc signing and notarization
separately.
