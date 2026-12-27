#!/usr/bin/env bash
# Run from a full checkout on Linux. Only the generated Android tree is modified.
set -euo pipefail
cd "$(dirname "$0")/.."
source mobile/env.sh
npm run android:web
cd mobile
cli=../node_modules/.bin/tauri
gen=src-tauri/gen/android
app=$gen/app
main=$app/src/main
pkg=us/spillerstech/tuldmi
mkdir -p src-tauri/icons
cp ../src-tauri/icons/icon.png src-tauri/icons/
"$cli" android init --ci --skip-targets-install

# Keep overlays small, audited, and independent of generated local paths.
mkdir -p "$main"/{assets/licenses,res/xml,java/$pkg} "$app/src/test/java/$pkg" "$app/src/androidTest/java/$pkg"
cp native/*.kt "$main/java/$pkg/"
cp test/*.kt "$app/src/test/java/$pkg/"
cp androidTest/*.kt "$app/src/androidTest/java/$pkg/"
cp native/AndroidManifest.xml "$main/"
debug_suffix=.debug
if [[ ${TULDMI_ANDROID_DEVICE_TEST:-0} == 1 ]]; then
    debug_suffix=.micprobe
    sed -i 's/android:label="@string\/app_name"/android:label="tuldMi Mic Check"/' "$main/AndroidManifest.xml"
fi
cp native/no_transfer.xml "$main/res/xml/"
cp ../src-tauri/resources/ggml-silero-v6.2.0.bin "$main/assets/"
cp ../src-tauri/licenses/*.txt ../LICENSE ../THIRD_PARTY_NOTICES.md "$main/assets/licenses/"
for dir in "$main"/res/mipmap-*; do
    cp ../src-tauri/icons/icon.png "$dir/ic_launcher.png"
done
sed -i -e '/testInstrumentationRunner =/d' -e '/^    defaultConfig {/a\        testInstrumentationRunner = "androidx.test.runner.AndroidJUnitRunner"' \
       -e '/applicationIdSuffix =/d' \
       -e 's/enable = true/enable = false/' "$app/build.gradle.kts"
# Set the suffix directly, independent of how the generator declares debug.
cat >>"$app/build.gradle.kts" <<GRADLE

dependencies {
    implementation("com.journeyapps:zxing-android-embedded:4.3.0")
}
android {
    buildTypes.getByName("debug").applicationIdSuffix = "$debug_suffix"
    buildTypes.getByName("release").applicationIdSuffix = ".phonelink"
}
GRADLE
sed -i -E '/^(org.gradle.(workers.max|jvmargs|configuration-cache)|kotlin.compiler.execution.strategy)=/d' "$gen/gradle.properties"
cat >>"$gen/gradle.properties" <<'PROPS'

org.gradle.workers.max=2
org.gradle.jvmargs=-Xmx1536m -XX:ActiveProcessorCount=3 -Dfile.encoding=UTF-8
kotlin.compiler.execution.strategy=in-process
org.gradle.configuration-cache=false
PROPS
if [[ "$TULDMI_ANDROID_TARGET" == x86_64 || ${TULDMI_ANDROID_DEVICE_TEST:-0} == 1 ]]; then
    "$cli" android build --ci --apk --debug --split-per-abi --target "$TULDMI_ANDROID_TARGET"
else
    "$cli" android build --ci --apk --target aarch64
fi
