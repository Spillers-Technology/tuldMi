#!/usr/bin/env bash
# Check the old/new signed APKs and (only with --apply) update the already-installed old app.
# Use a disposable, explicitly selected phone with a synthetic visit already recorded.
set -euo pipefail

usage() {
    echo "Usage: mobile/verify-upgrade.sh <adb-serial> <installed-version-apk> <new-signed-apk> [--apply]" >&2
    exit 2
}
[[ $# == 3 || $# == 4 ]] || usage
serial=$1
old_apk=$(realpath "$2")
new_apk=$(realpath "$3")
apply=${4:-}
[[ -z $apply || $apply == --apply ]] || usage
tools="${ANDROID_HOME:?Set ANDROID_HOME}/build-tools/37.0.0"
adb=${ADB:-adb}
package=us.spillerstech.tuldmi
tmp=$(mktemp -d)
trap 'rm -rf -- "$tmp"' EXIT

apk_info() {
    local apk=$1 badging
    badging=$("$tools/aapt" dump badging "$apk")
    grep -F "package: name='$package'" <<<"$badging" >/dev/null || {
        echo "wrong package in $apk" >&2; exit 1;
    }
    sed -n "s/^package:.*versionCode='\([^']*\)'.*/\1/p" <<<"$badging" | head -n 1
}
cert_sha256() {
    "$tools/apksigner" verify --verbose --print-certs "$1" 2>&1 |
        sed -n 's/^Signer #1 certificate SHA-256 digest: //p' | head -n 1
}

old_version=$(apk_info "$old_apk")
new_version=$(apk_info "$new_apk")
[[ $old_version =~ ^[0-9]+$ && $new_version =~ ^[0-9]+$ ]] || { echo "could not read APK versionCode" >&2; exit 1; }
(( new_version > old_version )) || { echo "new APK must have a higher versionCode" >&2; exit 1; }
old_cert=$(cert_sha256 "$old_apk")
new_cert=$(cert_sha256 "$new_apk")
[[ -n $old_cert && $old_cert == "$new_cert" ]] || { echo "APK signer certificates differ or are unreadable" >&2; exit 1; }

"$adb" -s "$serial" get-state | grep -Fx device >/dev/null
installed_info=$("$adb" -s "$serial" shell dumpsys package "$package" | tr -d '\r')
installed_version=$(sed -n -E 's/.*versionCode=([0-9]+).*/\1/p' <<<"$installed_info" | head -n 1)
[[ $installed_version == "$old_version" ]] || {
    echo "device must already have old APK versionCode $old_version installed (found ${installed_version:-none})" >&2
    exit 1
}
remote_apk=$("$adb" -s "$serial" shell pm path "$package" | tr -d '\r' | sed -n 's/^package://p' | head -n 1)
[[ -n $remote_apk ]] || { echo "could not locate installed APK" >&2; exit 1; }
"$adb" -s "$serial" pull "$remote_apk" "$tmp/installed.apk" >/dev/null
installed_cert=$(cert_sha256 "$tmp/installed.apk")
[[ -n $installed_cert && $installed_cert == "$new_cert" ]] || {
    echo "installed APK signer does not match release signer" >&2; exit 1;
}

echo "package=$package installed=$installed_version new=$new_version signer_sha256=$new_cert"
if [[ $apply == --apply ]]; then
    "$adb" -s "$serial" install -r "$new_apk"
    after=$("$adb" -s "$serial" shell dumpsys package "$package" | tr -d '\r')
    after_version=$(sed -n -E 's/.*versionCode=([0-9]+).*/\1/p' <<<"$after" | head -n 1)
    [[ $after_version == "$new_version" ]] || { echo "installed versionCode did not update" >&2; exit 1; }
    echo "upgrade installed; verify the pre-existing synthetic visit in the app"
else
    echo "dry run: pass --apply to install the update without uninstalling or clearing app data"
fi
