#!/usr/bin/env bash
# Run on a macOS build host from a complete checkout.
set -euo pipefail
cd "$(dirname "$0")/.."
./node_modules/.bin/tsc -p mobile/web
./node_modules/.bin/vite build --config ios/vite.config.ts
node ios/bundle-web.mjs
cp src-tauri/resources/ggml-silero-v6.2.0.bin ios/Resources/
xcodegen generate --spec ios/project.yml
