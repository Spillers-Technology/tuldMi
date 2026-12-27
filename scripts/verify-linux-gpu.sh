#!/usr/bin/env bash
# Explicit validation on a GPU host using the public fixture and local base.en weights.
set -euo pipefail
[[ "$(uname -sm)" == 'Linux x86_64' ]] || { echo 'Requires x86-64 Linux.' >&2; exit 2; }
: "${TULDMI_TEST_MODEL:?Point TULDMI_TEST_MODEL at ggml-base.en.bin}"
export TULDMI_TEST_MODEL="$(realpath "$TULDMI_TEST_MODEL")"
cd "$(dirname "$0")/.."
expected=a03779c86df3323075f5e796cb2ce5029f00ec8869eee3fdfb897afe36c6d002
printf '%s  %s\n' "$expected" "$TULDMI_TEST_MODEL" | sha256sum --check --status || {
  echo 'Base.en model SHA-256 mismatch.' >&2
  exit 1
}
export RUSTUP_TOOLCHAIN="${RUSTUP_TOOLCHAIN:-stable}"
export LIBCLANG_PATH="${LIBCLANG_PATH:-$(llvm-config --libdir)}"
headers=$(bash scripts/linux-vulkan-headers.sh)
export CPLUS_INCLUDE_PATH="$headers${CPLUS_INCLUDE_PATH:+:$CPLUS_INCLUDE_PATH}"
unset TULDMI_FORCE_CPU TULDMI_EXPECT_VULKAN GGML_VK_VISIBLE_DEVICES
test_cmd=(cargo test --locked -p tuldmi-engine --features whisper-gpu --test whisper_backend -- --ignored --nocapture)
TULDMI_EXPECT_BACKEND=Vulkan "${test_cmd[@]}"
TULDMI_EXPECT_BACKEND=CPU TULDMI_FORCE_CPU=1 "${test_cmd[@]}"
# Exercise Vulkan loader initialization with no available driver, without the CPU override.
TULDMI_EXPECT_BACKEND=CPU VK_DRIVER_FILES=/dev/null VK_ICD_FILENAMES=/dev/null "${test_cmd[@]}"
