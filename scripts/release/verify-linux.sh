#!/usr/bin/env bash
# Checks a built deb, rpm and AppImage. Prints PASS and FAIL lines and exits 1 on any FAIL. Installs and runs nothing.
#   scripts/release/verify-linux.sh dist-release
# Env: MAX_GLIBC, MAX_DEB_MB, MAX_RPM_MB, MAX_APPIMAGE_MB.
# scripts/release/test_release.py breaks stand-in packages one way per rule, so a rule that stops working is noticed.
set -euo pipefail
dir=$(realpath "${1:?usage: verify-linux.sh DIR}")
cd "$(dirname "$0")/../.."
MAX_GLIBC=${MAX_GLIBC:-2.36} # Debian 12
MAX_DEB_MB=${MAX_DEB_MB:-40}
MAX_RPM_MB=${MAX_RPM_MB:-40}
MAX_APPIMAGE_MB=${MAX_APPIMAGE_MB:-130} # 125 today; WebKitGTK and its libraries are most of it
APP_ID=io.github.infiniv.VoiceFlow
RULE=usr/lib/udev/rules.d/70-voiceflow-uinput.rules
for tool in dpkg-deb rpm rpm2cpio cpio unsquashfs readelf objdump python3; do
  command -v $tool >/dev/null || { echo "verify-linux: $tool is not installed" >&2; exit 2; }
done
bad=0
ok() { echo "PASS $*"; }
no() { echo "FAIL $*"; bad=1; }
check() { # check MESSAGE_WHEN_GOOD MESSAGE_WHEN_BAD COMMAND...
  local good=$1 wrong=$2
  shift 2
  if "$@"; then ok "$good"; else no "$wrong"; fi
}
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
set -E
trap 'echo "FAIL verify-linux itself stopped at line $LINENO"' ERR # never a silent exit

only() { # the one file with this extension
  local hits
  mapfile -t hits < <(find "$dir" -maxdepth 1 -type f -name "*.$1")
  if [ ${#hits[@]} != 1 ]; then no "found ${#hits[@]} .$1 files in $dir, need one" >&2; return 1; fi
  echo "${hits[0]}"
}
deb=$(only deb) && rpm=$(only rpm) && app=$(only AppImage) || exit 1
version=$(scripts/release/preflight.sh | sed -n 's/^version=//p')

# Libraries that come with a package we declare, or with every system. A new one has to be added here on purpose.
FROM_GTK="libgdk-3.so.0 libgobject-2.0.so.0 libglib-2.0.so.0 libgio-2.0.so.0 libcairo.so.2 libcairo-gobject.so.2
  libgdk_pixbuf-2.0.so.0 libpango-1.0.so.0 libpangocairo-1.0.so.0 libatk-1.0.so.0 libxkbcommon.so.0"
FROM_WEBKIT="libjavascriptcoregtk-4.1.so.0 libsoup-3.0.so.0 libgstreamer-1.0.so.0 libgstbase-1.0.so.0"
BASE="libc.so.6 libresolv.so.2 libm.so.6 libdl.so.2 libpthread.so.0 librt.so.1 ld-linux-x86-64.so.2 libgcc_s.so.1 libstdc++.so.6"
# Left to the desktop by AppImages: the loader and the drivers have to match the user's system.
HOST="$BASE libvulkan.so.1 libwayland-client.so.0 libwayland-egl.so.1 libwayland-cursor.so.0 libGL.so.1 libEGL.so.1
  libGLX.so.0 libGLdispatch.so.0 libOpenGL.so.0 libdrm.so.2 libgbm.so.1 libxcb.so.1 libX11.so.6 libX11-xcb.so.1
  libasound.so.2 libpipewire-0.3.so.0 libfontconfig.so.1 libfreetype.so.6 libharfbuzz.so.0 libfribidi.so.0
  libthai.so.0 libexpat.so.1 libz.so.1 libcom_err.so.2 libgpg-error.so.0 libp11-kit.so.0 libICE.so.6 libSM.so.6
  libuuid.so.1 libgmp.so.10"
declare -A DEB=(
  [libgtk-layer-shell.so.0]=libgtk-layer-shell0 [libpipewire-0.3.so.0]=libpipewire-0.3-0 [libasound.so.2]=libasound2
  [libwebkit2gtk-4.1.so.0]=libwebkit2gtk-4.1-0 [libgtk-3.so.0]=libgtk-3-0 [libdbus-1.so.3]=libdbus-1-3
  [libayatana-appindicator3.so.1]=libayatana-appindicator3-1 [libvulkan.so.1]=libvulkan1
)

elfs() { find "$1" -type f \( -path '*/bin/*' -o -name '*.so*' \) -print0; }
needed() { # what the programs and libraries under $1 load and it does not contain; reports "SONAME"
  elfs "$1" | { xargs -0 -r readelf -d 2>/dev/null || true; } | sed -n 's/.*NEEDED.*\[\(.*\)\]/\1/p'
  # Opened by name at run time, so it is in no NEEDED entry. Without it the app dies when it makes its tray icon.
  if grep -qa 'libayatana-appindicator3\.so\.1' "$1/usr/bin/voiceflow"; then echo libayatana-appindicator3.so.1; fi
}
has_word() { [[ " $(echo "$2" | tr '\n' ' ' | tr -s ' ') " == *" $1 "* ]]; }

common() { # common KIND ROOT MAX_MB FILE LIBDIR
  local kind=$1 root=$2 max=$3 file=$4 doc=$2/usr/share/doc/voiceflow mb glibc n lib entry shown
  mb=$(($(stat -c %s "$file") / 1000000))
  check "$kind: $mb MB" "$kind: $mb MB > $max" test "$mb" -le "$max"

  check "$kind: built for the release profile" "$kind: holds a dev build, not one for the release profile" \
    scripts/release/is-release.sh "$root/usr/bin/voiceflow"

  # objdump also meets scripts in bin/ and exits 1 for those; an empty answer still fails below.
  glibc=$(elfs "$root" | { xargs -0 -r objdump -T 2>/dev/null || true; } | grep -oE 'GLIBC_[0-9.]+' | sort -Vu | tail -1)
  check "$kind: needs $glibc" "$kind: needs $glibc, newer than $MAX_GLIBC" \
    test "$(printf 'GLIBC_%s\n%s\n' "$MAX_GLIBC" "${glibc:-GLIBC_unknown}" | sort -V | tail -1)" = "GLIBC_$MAX_GLIBC"

  # gstreamer-1.0/ holds Tauri's plugin that plays recordings.
  local allowed='^/usr/(bin/voiceflow|lib/voiceflow/(gstreamer-1\.0/)?lib[^/]+\.so[.0-9]*|share/applications/[^/]+\.desktop|share/icons/hicolor/[^/]+/apps/voiceflow\.png|share/doc/voiceflow/[^/]+|lib/udev/rules\.d/70-voiceflow-uinput\.rules)$'
  if [ "$kind" = AppImage ]; then allowed='^/(usr/(bin|lib|libexec|share)/.+|AppRun(\.wrapped)?|apprun-hooks/[^/]+|\.DirIcon|voiceflow\.(png|desktop))$'; fi
  local stray
  stray=$(cd "$root" && find . ! -type d | sed 's/^\.//' | grep -vE "$allowed" || true)
  check "$kind: every file is where it belongs" "$kind: unexpected files: $(echo "$stray" | head -5 | tr '\n' ' ')" test -z "$stray"

  check "$kind: has our licence" "$kind: no $doc/copyright with our licence" grep -qs 'MIT License' "$doc/copyright"
  local list=$doc/third-party-licenses.txt mark
  if [ -s "$list" ]; then
    for mark in 'Jost' 'SIL OPEN FONT LICENSE' 'transcribe-cpp-sys' 'The ggml authors' 'SCOWL word lists' 'vicinae-hotkey-v1' 'xx-hotkey-v1'; do
      check "$kind: licences name $mark" "$kind: third-party-licenses.txt does not name $mark" grep -qF "$mark" "$list"
    done
  else
    no "$kind: no third-party-licenses.txt"
  fi

  # ggml loads one Vulkan backend by name; the loader and the Wayland libraries have to be the system's.
  n=$(find "$root" -name libggml-vulkan.so -type f | wc -l)
  check "$kind: one Vulkan backend" "$kind: $n copies of libggml-vulkan.so" test "$n" = 1
  for lib in 'libvulkan.so*' 'libwayland-client.so*' 'libwayland-egl.so*' 'libwayland-cursor.so*'; do
    entry=$(find "$root" -name "$lib" -printf '%f ' -quit)
    check "$kind: leaves $lib to the system" "$kind: bundles $entry" test -z "$entry"
  done

  entry=$root/usr/share/applications/voiceflow.desktop
  if [ -f "$entry" ]; then
    check "$kind: the launcher says VoiceFlow" "$kind: the launcher entry has no Name=VoiceFlow" grep -qx 'Name=VoiceFlow' "$entry"
    check "$kind: the launcher starts voiceflow" "$kind: the launcher's Exec is not voiceflow" grep -qx 'Exec=voiceflow' "$entry"
    check "$kind: has the launcher's icon" "$kind: no voiceflow.png icon" test -f "$root/usr/share/icons/hicolor/128x128/apps/voiceflow.png"
  else
    no "$kind: no voiceflow.desktop"
  fi
  # grep's exit status for -L differs between versions, so only its output counts.
  shown=$({ grep -L '^NoDisplay=true' "$root"/usr/share/applications/*.desktop || true; } | wc -l)
  check "$kind: one launcher entry" "$kind: $shown launcher entries" test "$shown" = 1
  if command -v desktop-file-validate >/dev/null; then
    check "$kind: desktop files are valid" "$kind: desktop-file-validate refuses a desktop file" \
      desktop-file-validate "$root"/usr/share/applications/*.desktop
  fi
}

system_package() { # what deb and rpm share: system_package KIND ROOT DESCRIPTION POSTINST
  local kind=$1 root=$2 description=$3 post=$4
  # The desktop portal accepts our hotkey only from an app whose id has a desktop file.
  check "$kind: has $APP_ID.desktop" "$kind: no $APP_ID.desktop" test -f "$root/usr/share/applications/$APP_ID.desktop"
  check "$kind: has the uinput rule" "$kind: the uinput rule is missing or not packaging/linux's" \
    cmp -s "packaging/linux/${RULE##*/}" "$root/$RULE"
  # uaccess gives the device to the person signed in at the screen. A mode or a group would give it to more.
  check "$kind: only the person signed in gets the device" "$kind: the uinput rule gives the device to others" \
    test -z "$(grep -v '^#' "$root/$RULE" 2>/dev/null | grep -E 'MODE|GROUP|OWNER|RUN' || true)"
  check "$kind: the description explains the uinput rule" "$kind: the description does not mention /dev/uinput" grep -q '/dev/uinput' <<<"$description"
  check "$kind: the description says what the rule risks" "$kind: the description does not say that programs can then send key presses" \
    grep -q 'any program.*send key presses' <<<"$(tr '\n' ' ' <<<"$description" | tr -s ' ')"
  check "$kind: the rule works right after install" "$kind: nothing after install applies the uinput rule" grep -q 'udevadm trigger' <<<"$post"
}

mkdir "$tmp/deb" "$tmp/rpm" "$tmp/app"

dpkg-deb -x "$deb" "$tmp/deb"
common deb "$tmp/deb" "$MAX_DEB_MB" "$deb"
field() { dpkg-deb -f "$deb" "$1"; }
check "deb: version $version" "deb: version $(field Version), the code says $version" test "$(field Version)" = "$version"
mkdir "$tmp/control" && dpkg-deb -e "$deb" "$tmp/control"
system_package deb "$tmp/deb" "$(field Description)" "$(cat "$tmp/control/postinst" 2>/dev/null)"
declared=$(field Depends | sed 's/ *[,|] */\n/g; s/ *([^)]*)//g')
recommended=$(field Recommends | sed 's/ *[,|] */\n/g; s/ *([^)]*)//g')
while read -r lib; do
  if [ -n "$(find "$tmp/deb/usr/lib/voiceflow" -name "$lib")" ] || has_word "$lib" "$BASE $FROM_GTK $FROM_WEBKIT"; then continue; fi
  name=${DEB[$lib]:-}
  if [ -z "$name" ]; then no "deb: needs $lib, which verify-linux.sh maps to no package"; continue; fi
  if [ "$lib" = libvulkan.so.1 ]; then # only the GPU backend needs it; the CPU does the work without
    check "deb: recommends $name" "deb: loads $lib but does not recommend $name" has_word "$name" "$recommended"
  else
    check "deb: depends on $name" "deb: loads $lib but does not depend on $name" has_word "$name" "$declared"
  fi
done < <(needed "$tmp/deb" | sort -u)

# rpm2cpio exits 1 on the rpms Tauri writes although it unpacks them whole, so compare the files with the rpm's own list.
(cd "$tmp/rpm" && { rpm2cpio "$rpm" || true; } | cpio -idm --quiet)
check "rpm: unpacks whole" "rpm: the files inside are not the ones it lists" test -z "$(
  diff <(rpm -qp --nosignature --qf '[%{FILENAMES} %{FILESIZES} %{FILEMODES:perms}\n]' "$rpm" | awk '$3 !~ /^d/ {print $1, $2}' | sort) \
    <(cd "$tmp/rpm" && find . -type f -printf '/%P %s\n' | sort) || true)"
common rpm "$tmp/rpm" "$MAX_RPM_MB" "$rpm"
q() { rpm -qp --nosignature --qf "$1" "$rpm"; }
want=${version/-/\~}
check "rpm: version $want" "rpm: version $(q '%{VERSION}'), the code says $want" test "$(q '%{VERSION}')" = "$want"
check "rpm: x86_64" "rpm: architecture $(q '%{ARCH}')" test "$(q '%{ARCH}')" = x86_64
check "rpm: licence tag MIT" "rpm: licence tag '$(q '%{LICENSE}')'" test "$(q '%{LICENSE}')" = MIT
system_package rpm "$tmp/rpm" "$(q '%{DESCRIPTION}')" "$(q '%{POSTIN}')"
requires=$(rpm -qp --nosignature --requires "$rpm" | sed 's/ .*//')
recommends=$(rpm -qp --nosignature --recommends "$rpm" | sed 's/ .*//')
while read -r lib; do
  if [ -n "$(find "$tmp/rpm/usr/lib/voiceflow" -name "$lib")" ] || has_word "$lib" "$BASE $FROM_GTK $FROM_WEBKIT"; then continue; fi
  # By library name: Fedora and openSUSE call the packages differently, and both provide these.
  if [ "$lib" = libvulkan.so.1 ]; then
    check "rpm: recommends $lib" "rpm: loads $lib but does not recommend it" has_word "$lib()(64bit)" "$recommends"
  else
    check "rpm: requires $lib" "rpm: loads $lib but does not require $lib()(64bit)" has_word "$lib()(64bit)" "$requires"
  fi
done < <(needed "$tmp/rpm" | sort -u)

# An AppImage is an ELF program with a squashfs image after it. Read it without running it.
offset=$(python3 -I -c '
import struct, sys
with open(sys.argv[1], "rb") as f: h = f.read(64)
assert h[:5] == b"\x7fELF\x02", "not a 64-bit ELF"
print(struct.unpack_from("<Q", h, 0x28)[0] + struct.unpack_from("<H", h, 0x3A)[0] * struct.unpack_from("<H", h, 0x3C)[0])' "$app")
unsquashfs -quiet -no-progress -no-xattrs -force -dest "$tmp/app" -offset "$offset" "$app" >/dev/null
common AppImage "$tmp/app" "$MAX_APPIMAGE_MB" "$app"
check "AppImage: no udev rule, it cannot install one" "AppImage: carries a udev rule" test ! -e "$tmp/app/$RULE"
check "AppImage: carries libwebkit2gtk's licence" "AppImage: bundles libwebkit2gtk without its copyright file" \
  test -s "$tmp/app/usr/share/doc/libwebkit2gtk-4.1-0/copyright"
missing=0
while read -r lib; do
  if has_word "$lib" "$HOST" || [ -n "$(find "$tmp/app/usr" -name "$lib" -print -quit)" ]; then continue; fi
  no "AppImage: needs $lib and neither contains it nor may expect it from the system"
  missing=1
done < <(needed "$tmp/app" | sort -u)
if [ $missing = 0 ]; then ok "AppImage: contains every library it cannot expect from the system"; fi

if [ $bad = 0 ]; then echo "verify-linux: every rule passed"; else echo "verify-linux: FAILED"; fi
exit $bad
