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
device_abis=$(adb -s "$serial" shell getprop ro.product.cpu.abilist | tr -d '\r')
if [[ ",$device_abis," != *",$TULDMI_ANDROID_ABI,"* ]]; then
    echo "Selected device does not support $TULDMI_ANDROID_ABI (reported: $device_abis)." >&2
    exit 1
fi
cd "$root/mobile/src-tauri/gen/android"
task=connectedArm64DebugAndroidTest
if [[ "$TULDMI_ANDROID_TARGET" == x86_64 ]]; then
    tasks=$(./gradlew --no-daemon --console=plain :app:tasks --all)
    task=$(awk 'tolower($1) ~ /^connected(x86_?64|x64)debugandroidtest$/ {print $1}' <<< "$tasks")
    if [[ -z "$task" || "$task" == *$'\n'* ]]; then
        echo "Expected one x86_64 debug instrumentation task in the generated Gradle project." >&2
        exit 1
    fi
fi
./gradlew --no-daemon --console=plain ":app:$task"
