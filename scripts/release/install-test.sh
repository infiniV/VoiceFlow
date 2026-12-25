#!/bin/sh
# Installs one package in a clean distribution container, then starts the app on a virtual screen.
#   docker run --rm -v "$PWD:/w:ro" debian:12 sh /w/scripts/release/install-test.sh deb /w/dist-release
# Libraries are checked before any test tool is installed, because a tool could bring in one the package forgot.
set -eu
kind=${1:?usage: install-test.sh deb|rpm|AppImage DIR} dir=${2:?usage: install-test.sh deb|rpm|AppImage DIR}
fail() { echo "FAIL $kind: $*" >&2; exit 1; }
if [ ! -e /.dockerenv ] && [ ! -e /run/.containerenv ]; then fail "only inside a throwaway container"; fi
cd /tmp
case $kind in
  deb)
    export DEBIAN_FRONTEND=noninteractive
    apt-get update -qq
    apt-get install -y --no-install-recommends "$dir"/*.deb >/dev/null
    ;;
  rpm)
    # The rpm signature is added later in the release, so this checks dependencies, not the signature.
    dnf install -y --nogpgcheck --setopt=install_weak_deps=False "$dir"/*.rpm >/dev/null
    ;;
  AppImage)
    # What an AppImage expects any desktop to have. GTK is not on the list: it has to come from the image. Without the file
    # types of shared-mime-info GTK can't read a PNG and ends the app.
    pacman -Syu --noconfirm --needed mesa libglvnd wayland libx11 alsa-lib libpipewire fontconfig freetype2 harfbuzz \
      fribidi libthai p11-kit shared-mime-info >/dev/null
    cp "$dir"/*.AppImage app.AppImage
    chmod +x app.AppImage
    ./app.AppImage --appimage-extract >/dev/null
    ;;
  *) fail "unknown package kind" ;;
esac

if [ "$kind" = AppImage ]; then
  bin=/tmp/squashfs-root/AppRun
else
  bin=/usr/bin/voiceflow
  for f in "$bin" /usr/lib/voiceflow/*.so*; do
    # The GPU backend may miss its loader: the CPU does the work then.
    missing=$(ldd "$f" | grep 'not found' | grep -v libvulkan || true)
    [ -z "$missing" ] || fail "$f: $missing"
  done
  ldconfig -p | grep -q 'libayatana-appindicator3\.so\.1' || fail "the tray library is not installed"
  [ -f /usr/lib/udev/rules.d/70-voiceflow-uinput.rules ] || fail "no uinput rule"
fi
echo "PASS $kind: installs, all libraries resolve"

"$bin" doctor >doctor.json
grep -q '"rows"' doctor.json || fail "voiceflow doctor printed no rows"
echo "PASS $kind: voiceflow doctor answers"

case $kind in
  deb) apt-get install -y --no-install-recommends xvfb dbus >/dev/null ;;
  rpm) dnf install -y xorg-x11-server-Xvfb dbus-daemon >/dev/null ;;
  AppImage) pacman -S --noconfirm --needed xorg-server-xvfb dbus >/dev/null ;;
esac
export HOME=/tmp/home XDG_RUNTIME_DIR=/tmp/run DISPLAY=:99
mkdir -p "$HOME"
mkdir -m 700 "$XDG_RUNTIME_DIR"
Xvfb :99 -screen 0 1280x800x24 >/dev/null 2>&1 &
sleep 2
dbus-run-session -- "$bin" >app.log 2>&1 &
app=$!
# The app logs this once its tray icon exists, which is the last step of a start.
n=0
until grep -q 'tray-ready' app.log; do
  n=$((n + 1))
  if [ $n -gt 60 ] || ! kill -0 $app 2>/dev/null; then tail -30 app.log >&2; fail "the app did not start"; fi
  sleep 1
done
sleep 5
kill -0 $app 2>/dev/null || { tail -30 app.log >&2; fail "the app died after starting"; }
if grep -q 'panicked' app.log; then tail -30 app.log >&2; fail "the app panicked"; fi
echo "PASS $kind: the app starts and keeps running"
