#!/usr/bin/env bash
# Puts the programs Tauri would download to make an AppImage into CACHE, checked by hash, so it downloads nothing itself.
# Two of its addresses are rebuilt in place, and one file (the runtime) ends up inside every AppImage we ship.
#   scripts/release/appimage-tools.sh CACHE [runtime]   `runtime`: only that file. Without it, then run `tauri bundle` with XDG_CACHE_HOME=CACHE LDAI_RUNTIME_FILE=CACHE/runtime
# Names and folders are tauri-bundler's (2.11.1, linuxdeploy.rs, prepare_tools). Check them again when @tauri-apps/cli moves.
set -euo pipefail
cache=${1:?usage: appimage-tools.sh CACHE [runtime]}
fetch() { # fetch PATH SHA256 URL
  local f=$cache/$1
  mkdir -p "$(dirname "$f")"
  if ! echo "$2  $f" | sha256sum -c --quiet - >/dev/null 2>&1; then
    curl -fsSL --retry 3 -o "$f" "$3"
    echo "$2  $f" | sha256sum -c --quiet -
  fi
  chmod +x "$f"
}
gh=https://github.com
fetch runtime 2fca8b443c92510f1483a883f60061ad09b46b978b2631c807cd873a47ec260d \
  $gh/AppImage/type2-runtime/releases/download/20251108/runtime-x86_64
[ "${2:-}" = runtime ] && exit
fetch tauri/AppRun-x86_64 f30140a43a0a59e46db21bdefdf749b9e9f2c6946e92afabbacf98b8ae73fb4f \
  $gh/tauri-apps/binary-releases/releases/download/apprun-old/AppRun-x86_64
fetch tauri/linuxdeploy-07333c6-x86_64/linuxdeploy-07333c6-x86_64.AppImage \
  36a2d7e274d12e1050d0e9ecfe11d339ed54720b2bec464c286d53f8b07f5c62 \
  $gh/tauri-apps/binary-releases/releases/download/linuxdeploy-07333c6/linuxdeploy-x86_64.AppImage
fetch tauri/linuxdeploy-plugin-appimage-x86_64/linuxdeploy-plugin-appimage.AppImage \
  992d502a248e14ab185448ddf6f6e7d25558cb84d4623c354c3af350c25fccb3 \
  $gh/linuxdeploy/linuxdeploy-plugin-appimage/releases/download/1-alpha-20250213-1/linuxdeploy-plugin-appimage-x86_64.AppImage
