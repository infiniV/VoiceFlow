#!/usr/bin/env bash
# Checks a built Linux package set in a directory. Every rule is a way a package has failed on a real machine.
#   scripts/release/verify-linux.sh dist-release
set -euo pipefail
dir=$(realpath "${1:?usage: verify-linux.sh DIR}")
MAX_GLIBC=${MAX_GLIBC:-2.36} # Debian 12
MAX_DEB_MB=${MAX_DEB_MB:-40}
MAX_APPIMAGE_MB=${MAX_APPIMAGE_MB:-130} # 125 today; WebKitGTK and its libraries are most of it
bad=0
ok() { echo "PASS $*"; }
no() { echo "FAIL $*"; bad=1; }
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT

deb=$(find "$dir" -name '*.deb' | head -1)
rpm=$(find "$dir" -name '*.rpm' | head -1)
app=$(find "$dir" -name '*.AppImage' | head -1)
[ -n "$deb" ] && [ -n "$rpm" ] && [ -n "$app" ] || { no "need one deb, rpm and AppImage in $dir"; exit 1; }

mb() { echo $(($(stat -c %s "$1") / 1000000)); }
[ "$(mb "$deb")" -le "$MAX_DEB_MB" ] && ok "deb $(mb "$deb") MB" || no "deb $(mb "$deb") MB > $MAX_DEB_MB"
[ "$(mb "$app")" -le "$MAX_APPIMAGE_MB" ] && ok "AppImage $(mb "$app") MB" || no "AppImage $(mb "$app") MB > $MAX_APPIMAGE_MB"

mkdir "$tmp/deb" "$tmp/ctl" "$tmp/app"
(cd "$tmp/deb" && ar p "$deb" data.tar.gz | tar xz)
(cd "$tmp/ctl" && ar p "$deb" control.tar.gz | tar xz)
(cd "$tmp/app" && chmod +x "$app" && "$app" --appimage-extract >/dev/null)

bin=$(find "$tmp/deb/usr/bin" -type f | head -1)
glibc=$(find "$tmp/deb" -type f \( -path '*/bin/*' -o -name '*.so*' \) -exec objdump -T {} + 2>/dev/null |
  grep -oE 'GLIBC_[0-9.]+' | sort -Vu | tail -1)
[ "$(printf 'GLIBC_%s\n%s\n' "$MAX_GLIBC" "$glibc" | sort -V | tail -1)" = "GLIBC_$MAX_GLIBC" ] &&
  ok "needs $glibc" || no "needs $glibc, newer than $MAX_GLIBC"

# A library the binary links but the package does not declare stops the app from starting on a clean system.
declare -A pkg=(
  [libgtk-layer-shell.so.0]=libgtk-layer-shell0 [libpipewire-0.3.so.0]=libpipewire-0.3-0 [libasound.so.2]=libasound2
  [libwebkit2gtk-4.1.so.0]=libwebkit2gtk-4.1-0 [libgtk-3.so.0]=libgtk-3-0
)
needed=$(readelf -d "$bin" | sed -n 's/.*NEEDED.*\[\(.*\)\]/\1/p')
for lib in "${!pkg[@]}"; do
  grep -qx "$lib" <<<"$needed" || continue
  grep -E '^Depends:' "$tmp/ctl/control" | grep -q "${pkg[$lib]}" &&
    ok "deb declares ${pkg[$lib]}" || no "deb links $lib but does not depend on ${pkg[$lib]}"
done
grep -qE '^Description: .{10,}' "$tmp/ctl/control" && ok "deb has a description" || no "deb has no description"

# One Vulkan backend per package, and never the loader: it must match the user's driver.
for root in "$tmp/deb" "$tmp/app/squashfs-root"; do
  n=$(find "$root" -name 'libggml-vulkan.so' -type f | wc -l)
  [ "$n" = 1 ] && ok "$(basename "$root"): one Vulkan backend" || no "$(basename "$root"): $n copies of libggml-vulkan.so"
done
for lib in 'libvulkan.so*' 'libwayland-client.so*' 'libwayland-egl.so*'; do
  hit=$(find "$tmp/app/squashfs-root" -name "$lib" | head -1)
  [ -z "$hit" ] && ok "AppImage leaves $lib to the system" || no "AppImage bundles ${hit##*/}"
done
exit $bad
