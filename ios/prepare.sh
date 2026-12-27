#!/usr/bin/env bash
# Run on a macOS build host from a complete checkout.
set -euo pipefail
cd "$(dirname "$0")/.."
npm run android:web
mkdir -p ios/Resources/Web
cp -R mobile/web/dist/. ios/Resources/Web/
cp src-tauri/resources/ggml-silero-v6.2.0.bin ios/Resources/
xcodegen generate --spec ios/project.yml
