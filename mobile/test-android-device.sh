#!/usr/bin/env bash
# Run native Android instrumentation on an explicitly selected disposable device.
set -euo pipefail
root=$(cd "$(dirname "$0")/.." && pwd)
cd "$root"
source "$root/mobile/env.sh"
serial=${1:?Usage: mobile/test-android-device.sh <adb-serial>}
export ANDROID_SERIAL="$serial"
if [[ "$(adb devices | awk '$2 == "device" {print $1}')" != "$serial" ]]; then
    echo "Connect only the selected disposable device before running instrumentation." >&2
    exit 1
fi
adb -s "$serial" get-state | grep -Fx device >/dev/null
cd "$root/mobile/src-tauri/gen/android"
./gradlew --no-daemon --console=plain :app:connectedArm64DebugAndroidTest
