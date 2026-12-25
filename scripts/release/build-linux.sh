#!/usr/bin/env bash
# Builds the Linux packages into dist-release/. Run inside the Debian 12 container (scripts/release/linux-deps.sh).
#   scripts/release/build-linux.sh
# Env: CARGO_TARGET_DIR, VF_OUT (where the packages go; replaces packages there), VF_BUILD_CONFIG (extra `--config` JSON, such as another version).
set -euo pipefail
cd "$(dirname "$0")/../.."
export APPIMAGE_EXTRACT_AND_RUN=1 # linuxdeploy is an AppImage, and containers have no FUSE
# The loader has to match the user's driver, and the Wayland libraries have to match their compositor and Mesa.
export LINUXDEPLOY_EXCLUDED_LIBRARIES="libvulkan.so*;libwayland-client.so*;libwayland-egl.so*;libwayland-cursor.so*"
OUT=${VF_OUT:-$PWD/dist-release}
TARGET=${CARGO_TARGET_DIR:-$PWD/target}
TAURI=(pnpm -C app exec tauri)
CONF=(--config src-tauri/tauri.vulkan.conf.json --config src-tauri/tauri.linux-release.conf.json)
if [ -n "${VF_BUILD_CONFIG:-}" ]; then CONF+=(--config "$VF_BUILD_CONFIG"); fi

. scripts/release/vulkan-env.sh
export VOICEFLOW_CHANNEL=release

node scripts/release/licenses.mjs app/src-tauri/third-party-licenses.txt

"${TAURI[@]}" build --no-bundle --features layer-shell,vulkan "${CONF[@]}"
scripts/release/is-release.sh "$TARGET/release/voiceflow"

# ggml drops the fast GPU shaders without an error when glslc cannot compile them.
# The build script's log is `output` in older Cargo and `run/stdout` in newer.
for ext in GL_KHR_cooperative_matrix GL_EXT_integer_dot_product; do
  grep -rqs --include=output --include=stdout -e "-- $ext supported by glslc" "$TARGET"/release/build/transcribe-cpp-sys* ||
    { echo "build-linux: the Vulkan backend was built without $ext" >&2; exit 1; }
done

# build.rs copies each library under three names (libx.so, .so.1, .so.1.1.0) as full files. Only the SONAME is loaded.
LIBS=app/src-tauri/transcribe-libs
rm -f "$LIBS"/libtranscribe.so "$LIBS"/libtranscribe.so.*.*.* "$LIBS"/libggml.so "$LIBS"/libggml.so.*.*.* \
  "$LIBS"/libggml-base.so "$LIBS"/libggml-base.so.*.*.*

mkdir -p "$OUT"
rm -rf "$TARGET/release/bundle" "$OUT"/*.deb "$OUT"/*.rpm "$OUT"/*.AppImage
"${TAURI[@]}" bundle --bundles deb,rpm --features layer-shell,vulkan "${CONF[@]}"
# The AppImage gets the same libraries through `appimage.files` (/usr/lib, where linuxdeploy's libtranscribe looks), so
# the resources would be a second 45 MB copy of the Vulkan backend. linuxdeploy resolves them through LD_LIBRARY_PATH.
TOOLS=$TARGET/appimage-tools
scripts/release/appimage-tools.sh "$TOOLS"
XDG_CACHE_HOME=$TOOLS LDAI_RUNTIME_FILE=$TOOLS/runtime \
  LD_LIBRARY_PATH="$PWD/$LIBS${LD_LIBRARY_PATH:+:$LD_LIBRARY_PATH}" "${TAURI[@]}" bundle --bundles appimage --features layer-shell,vulkan "${CONF[@]}" --config '{"bundle":{"resources":null}}' 2>&1 |
  tee "$TARGET/bundle.log"

if grep -aqsi downloading "$TARGET/bundle.log"; then echo "build-linux: Tauri downloaded a tool appimage-tools.sh does not pin" >&2; exit 1; fi

find "$TARGET/release/bundle" -maxdepth 2 -type f \( -name '*.deb' -o -name '*.rpm' -o -name '*.AppImage' -o -name '*.sig' \) \
  -exec cp {} "$OUT/" \;
ls -l "$OUT"
