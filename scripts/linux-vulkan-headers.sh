#!/usr/bin/env bash
# Run from the repo root. Print a compatible C++ include path for whisper.cpp.
set -euo pipefail
if grep -q '^#define VK_EXT_layer_settings ' /usr/include/vulkan/vulkan_core.h 2>/dev/null; then
  printf '%s\n' /usr/include
  exit 0
fi

# Debian 12 has the loader and glslc but its Vulkan-Hpp lacks vk::LayerSettingEXT.
# Pin the Debian 13 headers only. Never install or link a newer system library.
deb=libvulkan-dev_1.4.309.0-1_amd64.deb
digest=8d329d465e16168afff58b1bd0dd6db46aac2cc3f56054a481b25a04e90b345a
dir="$PWD/scratch/vulkan"
mkdir -p "$dir"
if [[ ! -f "$dir/$deb" ]]; then
  download=$(mktemp "$dir/download.XXXXXXXX")
  trap 'rm -f -- "$download"' EXIT
  curl -fsSL --retry 3 --connect-timeout 15 \
    "https://deb.debian.org/debian/pool/main/v/vulkan-loader/$deb" -o "$download"
  printf '%s  %s\n' "$digest" "$download" | sha256sum --check --status
  mv "$download" "$dir/$deb"
fi
printf '%s  %s\n' "$digest" "$dir/$deb" | sha256sum --check --status || {
  echo "Vulkan header checksum mismatch in $dir/$deb" >&2
  exit 1
}
dpkg-deb --fsys-tarfile "$dir/$deb" | tar -xf - -C "$dir" ./usr/include
printf '%s\n' "$dir/usr/include"
