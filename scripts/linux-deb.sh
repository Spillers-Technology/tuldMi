#!/usr/bin/env bash
# Build from a checkout with npm ci already completed.
set -euo pipefail
cd "$(dirname "$0")/.."
if [[ "$(uname -sm)" != 'Linux x86_64' ]]; then
  echo 'The Debian preview requires a native x86_64 Linux build host.' >&2
  exit 1
fi
profile=()
cargo_args=(--locked)
gpu=true
config=(--config src-tauri/tauri.bundle.conf.json)
for option in "$@"; do
  case "$option" in
    --debug) profile=(--debug) ;;
    --cpu-only)
      gpu=false
      cargo_args+=(--no-default-features)
      # The CPU package does not load Vulkan. Keep other package requirements in sync.
      config+=(--config "$(node -e '
        const { deb } = require("./src-tauri/tauri.linux.conf.json").bundle.linux;
        deb.depends = deb.depends.filter(name => name !== "libvulkan1");
        console.log(JSON.stringify({ bundle: { linux: { deb } } }));
      ')")
      ;;
    *) echo 'Usage: bash scripts/linux-deb.sh [--debug] [--cpu-only]' >&2; exit 2 ;;
  esac
done
# Override this repository's Windows Rust and bindgen defaults.
export RUSTUP_TOOLCHAIN="${RUSTUP_TOOLCHAIN:-stable}"
export LIBCLANG_PATH="${LIBCLANG_PATH:-$(llvm-config --libdir)}"
test -f "$LIBCLANG_PATH/libclang.so" || { echo "Missing libclang.so in $LIBCLANG_PATH" >&2; exit 1; }
if "$gpu"; then
  headers=$(bash scripts/linux-vulkan-headers.sh)
  export CPLUS_INCLUDE_PATH="$headers${CPLUS_INCLUDE_PATH:+:$CPLUS_INCLUDE_PATH}"
fi
node scripts/build-sidecars.mjs "${profile[@]}"
npm run tauri -- build --ci "${profile[@]}" --bundles deb "${config[@]}" -- "${cargo_args[@]}"
