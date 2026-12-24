#!/usr/bin/env bash
# Lints the app with the features users get. scripts/check.sh builds without them, so nothing else would notice them break.
#   scripts/ci/shipped-features.sh      Linux: the GPU backend and the layer-shell pill. Windows: the GPU backend. macOS: neither.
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
