#!/usr/bin/env bash
# Lints the app with the features users get. scripts/check.sh builds without them, so nothing else would notice them break.
#   scripts/ci/shipped-features.sh      Linux: the GPU backend and the layer-shell pill. Windows: the GPU backend. macOS: neither.
# On Linux also the app without the updater, as package managers build it: nothing of the updater may be in it.
# Linux outside the container needs the Vulkan SDK of scripts/release/linux-deps.sh: set VULKAN_SDK to its x86_64 folder.
set -euo pipefail
cd "$(dirname "$0")/../.."
case $(uname -s) in
  Linux) features=custom-protocol,layer-shell,vulkan; . scripts/release/vulkan-env.sh ;;
  MINGW* | MSYS*) features=custom-protocol,vulkan ;;
  *) features=custom-protocol ;;
esac
mkdir -p app/dist # custom-protocol embeds the built frontend; an empty one is enough to compile
cargo clippy --locked -p voiceflow --features "$features" -- -D warnings
if [ "$(uname -s)" = Linux ]; then
  cargo clippy --locked -p voiceflow --no-default-features --features "$features" -- -D warnings
  if cargo tree --locked -p voiceflow --no-default-features --features "$features" -e normal --prefix none | grep -q '^vf-update '; then
    echo "shipped-features: --no-default-features still has the updater in it" >&2
    exit 1
  fi
fi
# The program looks for the GPU libraries beside itself; the build script once left them in another folder.
if [ "$(uname -s)" = Linux ] && [ ! -f "${CARGO_TARGET_DIR:-target}/debug/libtranscribe.so" ]; then
  echo "shipped-features: app/src-tauri/build.rs did not put the libraries beside the program" >&2
  exit 1
fi
