#!/usr/bin/env bash
# Builds the Linux packages into dist-release/. Run inside the Debian 12 container (scripts/release/linux-deps.sh).
#   scripts/release/build-linux.sh
# Env: CARGO_TARGET_DIR, VF_BUILD_CONFIG (extra `--config` JSON: updater key, version).
set -euo pipefail
cd "$(dirname "$0")/../.."
export APPIMAGE_EXTRACT_AND_RUN=1 # linuxdeploy is an AppImage, and containers have no FUSE
# The loader has to match the user's driver, and the Wayland libraries have to match their compositor and Mesa.
export LINUXDEPLOY_EXCLUDED_LIBRARIES="libvulkan.so*;libwayland-client.so*;libwayland-egl.so*;libwayland-cursor.so*"
OUT=$PWD/dist-release
TARGET=${CARGO_TARGET_DIR:-$PWD/target}
TAURI=(pnpm -C app exec tauri)
CONF=(--config src-tauri/tauri.vulkan.conf.json --config src-tauri/tauri.linux-release.conf.json)
if [ -n "${VF_BUILD_CONFIG:-}" ]; then CONF+=(--config "$VF_BUILD_CONFIG"); fi

"${TAURI[@]}" build --no-bundle --features layer-shell,vulkan "${CONF[@]}"

# build.rs copies each library under three names (libx.so, .so.1, .so.1.1.0) as full files. Only the SONAME is loaded.
LIBS=app/src-tauri/transcribe-libs
rm -f "$LIBS"/libtranscribe.so "$LIBS"/libtranscribe.so.*.*.* "$LIBS"/libggml.so "$LIBS"/libggml.so.*.*.* \
  "$LIBS"/libggml-base.so "$LIBS"/libggml-base.so.*.*.*

rm -rf "$TARGET/release/bundle" "$OUT"
"${TAURI[@]}" bundle --bundles deb,rpm --features layer-shell,vulkan "${CONF[@]}"
# The AppImage gets the same libraries through `appimage.files` (/usr/lib, where linuxdeploy's libtranscribe looks), so
# the resources would be a second 45 MB copy of the Vulkan backend.
"${TAURI[@]}" bundle --bundles appimage --features layer-shell,vulkan "${CONF[@]}" --config '{"bundle":{"resources":null}}'

mkdir -p "$OUT"
find "$TARGET/release/bundle" -maxdepth 2 -type f \( -name '*.deb' -o -name '*.rpm' -o -name '*.AppImage' -o -name '*.sig' \) \
  -exec cp {} "$OUT/" \;
ls -l "$OUT"
