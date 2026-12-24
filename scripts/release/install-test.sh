#!/bin/sh
# Installs one package in a clean distribution container and starts the binary.
#   install-test.sh deb|rpm|AppImage DIR
set -eu
kind=$1 dir=$2
cd /tmp
case $kind in
  deb)
    apt-get update -qq
    apt-get install -y --no-install-recommends "$dir"/*.deb >/dev/null
    bin=/usr/bin/voiceflow
    ;;
  rpm)
    # The updater and rpm signatures are added later, so this checks dependencies, not the signature.
    dnf install -y --nogpgcheck "$dir"/*.rpm >/dev/null
    bin=/usr/bin/voiceflow
    ;;
  AppImage)
    # An AppImage expects a desktop: these are the libraries it leaves to the system on purpose.
    pacman -Syu --noconfirm --needed mesa libglvnd wayland gtk3 alsa-lib fontconfig >/dev/null
    cp "$dir"/*.AppImage app.AppImage
    chmod +x app.AppImage
    ./app.AppImage --appimage-extract >/dev/null
    bin=/tmp/squashfs-root/AppRun
    ;;
esac
if [ "$kind" != AppImage ]; then
  if ldd "$bin" | grep 'not found'; then echo "install-test: missing libraries" >&2; exit 1; fi
fi
"$bin" doctor > doctor.json
grep -q '"rows"' doctor.json
echo "install-test: $kind starts"
