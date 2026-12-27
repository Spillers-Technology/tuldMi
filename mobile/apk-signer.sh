#!/usr/bin/env bash
# The same certificate may be reported once per APK signature scheme.
# Accept a single verified identity. Reject absent, malformed or multiple signers.
set -euo pipefail
tools="${ANDROID_HOME:?Set ANDROID_HOME}/build-tools/37.0.0"
report=$("$tools/apksigner" verify --verbose --print-certs "${1:?Specify an APK}")
digest=$(awk 'tolower($0) ~ /signer.*certificate sha-256 digest:/ {print tolower($NF)}' <<<"$report" | LC_ALL=C sort -u)
if [[ ! $digest =~ ^[0-9a-f]{64}$ ]]; then
    echo "Expected a single verified signer for $1" >&2
    grep -i 'certificate SHA-256 digest:' <<<"$report" >&2 || true
    exit 1
fi
printf '%s\n' "$digest"
