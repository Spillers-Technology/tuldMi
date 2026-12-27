#!/usr/bin/env bash
# Inspect the packaged release, independently of the generated Gradle project.
set -euo pipefail
apk=${1:?Specify the APK to check}
tools="${ANDROID_HOME:?}/build-tools/37.0.0"
tmp=$(mktemp -d)
trap 'rm -rf -- "$tmp"' EXIT
"$tools/aapt" dump badging "$apk" >"$tmp/badging"
grep -F "package: name='us.spillerstech.tuldmi.phonelink'" "$tmp/badging"
grep -F "versionCode='4' versionName='0.4.0'" "$tmp/badging"
grep -Fx "application-label:'tuldMi'" "$tmp/badging"
grep -Fx "sdkVersion:'29'" "$tmp/badging"
grep -E "^native-code: 'arm64-v8a'[[:space:]]*$" "$tmp/badging"
grep -F "launchable-activity: name='us.spillerstech.tuldmi.MainActivity'" "$tmp/badging"
if grep -q 'application-debuggable' "$tmp/badging"; then exit 1; fi
for perm in CAMERA RECORD_AUDIO FOREGROUND_SERVICE_MICROPHONE POST_NOTIFICATIONS; do
    grep -F "'android.permission.$perm'" "$tmp/badging"
done
unzip -q "$apk" 'lib/*' 'assets/ggml-silero-v6.2.0.bin' -d "$tmp"
echo "2aa269b785eeb53a82983a20501ddf7c1d9c48e33ab63a41391ac6c9f7fb6987  $tmp/assets/ggml-silero-v6.2.0.bin" | sha256sum -c -
libs=$tmp/lib/arm64-v8a
test -s "$libs/libc++_shared.so"
for lib in "$libs"/*.so; do
    readelf -lW "$lib" | awk '$1 == "LOAD" { seen=1; if ($NF != "0x4000" && $NF != "0x10000") bad=1 } END { exit !seen || bad }'
done
nm -D "$libs/libtuldmi_android.so" >"$tmp/symbols"
for method in begin segment beginDual segmentDual encode decode transcribe; do
    grep -F " T Java_us_spillerstech_tuldmi_NativeSpeech_$method" "$tmp/symbols"
done
grep -F ' T Java_us_spillerstech_tuldmi_PhoneTransfer_send' "$tmp/symbols"
"$tools/zipalign" -c -P 16 4 "$apk"
if [[ ${2:-} != --unsigned ]]; then
    "$tools/apksigner" verify --verbose --print-certs "$apk"
fi
sha256sum "$apk"
