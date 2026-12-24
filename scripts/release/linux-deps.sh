#!/usr/bin/env bash
# Build dependencies for the Linux release, on Debian 12 (glibc 2.36, WebKitGTK 4.1). Run as root in the container that
# release.yml uses. Debian 12 is the floor: anything newer raises the glibc the packages demand from users.
set -euo pipefail
. /etc/os-release
[ "$ID $VERSION_ID" = "debian 12" ] || { echo "linux-deps: expected Debian 12, got $PRETTY_NAME" >&2; exit 1; }

export DEBIAN_FRONTEND=noninteractive
# APT_MIRROR=http://host/debian: a nearer mirror for local runs.
if [ -n "${APT_MIRROR:-}" ]; then sed -i "s#http://deb.debian.org/debian\$#$APT_MIRROR#" /etc/apt/sources.list.d/debian.sources; fi
apt-get update -qq
apt-get install -y --no-install-recommends \
  build-essential ca-certificates clang cmake cpio curl desktop-file-utils file git libclang-dev ninja-build patchelf \
  pkg-config python3 rpm squashfs-tools xdg-utils xz-utils zstd \
  libasound2-dev libayatana-appindicator3-dev libdbus-1-dev libgtk-layer-shell-dev libpipewire-0.3-dev librsvg2-dev \
  libssl-dev libudev-dev libwayland-dev libwebkit2gtk-4.1-dev libx11-dev libxi-dev libxkbcommon-dev libxtst-dev

NODE=${NODE_VERSION:-24.14.0}
if ! command -v node >/dev/null; then
  curl -fsSL "https://nodejs.org/dist/v$NODE/node-v$NODE-linux-x64.tar.xz" | tar xJ -C /usr/local --strip-components=1
fi
if ! command -v cargo >/dev/null; then
  curl -fsSL https://sh.rustup.rs | sh -s -- -y --profile minimal --default-toolchain "${RUST_VERSION:-1.99.1}"
fi

# Debian 12's Vulkan headers (1.3.239) are too old to compile ggml-vulkan, and its glslc makes ggml leave out the
# cooperative-matrix and integer-dot shaders without failing. Same SDK version as the Windows build.
SDK=1.4.309.0
SDK_SHA=616a25a9d8b33336e83957f97ca273b8e95461649723354300d02c26ae52a1f6
if [ ! -x "/opt/vulkan/$SDK/x86_64/bin/glslc" ]; then
  tarball=${VULKAN_SDK_TARBALL:-/tmp/vulkan-sdk.tar.xz}
  [ -f "$tarball" ] || curl -fsSL --retry 3 -o "$tarball" \
    "https://sdk.lunarg.com/sdk/download/$SDK/linux/vulkansdk-linux-x86_64-$SDK.tar.xz"
  echo "$SDK_SHA  $tarball" | sha256sum -c -
  mkdir -p /opt/vulkan
  tar xJf "$tarball" -C /opt/vulkan "$SDK/x86_64/bin/glslc" "$SDK/x86_64/include" "$SDK/x86_64/share/cmake" \
    --wildcards "$SDK/x86_64/lib/libvulkan.so*"
fi
"/opt/vulkan/$SDK/x86_64/bin/glslc" --version | head -1
