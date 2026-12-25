#!/usr/bin/env bash
# Puts the SPIRV-Headers of our Vulkan SDK version where CMake finds them. The Windows SDK that CI installs has none.
#   scripts/release/spirv-headers.sh DIR      prints the TRANSCRIBE_CMAKE_ARGS line for $GITHUB_ENV
set -euo pipefail
dir=${1:?usage: spirv-headers.sh DIR}
COMMIT=09913f088a1197aba4aefd300a876b2ebbaa3391 # tag vulkan-sdk-1.4.309.0
{
  git init -q "$dir/src"
  git -C "$dir/src" fetch -q --depth 1 https://github.com/KhronosGroup/SPIRV-Headers "$COMMIT"
  git -C "$dir/src" checkout -q FETCH_HEAD
  cmake -S "$dir/src" -B "$dir/build" -DCMAKE_INSTALL_PREFIX="$dir/out" -DSPIRV_HEADERS_ENABLE_TESTS=OFF
  cmake --install "$dir/build" --config Release
} >&2
found=$(cd "$dir/out/share/cmake/SPIRV-Headers" && { pwd -W 2>/dev/null || pwd; }) # C:/... on Windows
echo "TRANSCRIBE_CMAKE_ARGS=-DSPIRV-Headers_DIR=$found"
