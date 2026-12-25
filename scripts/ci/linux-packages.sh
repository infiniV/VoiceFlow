#!/usr/bin/env bash
# System packages for the Linux jobs of ci.yml. Installing them takes half a minute on Ubuntu and two in the Debian 12
# container, so the files an install wrote are kept as one tar file in the job's cache.
#   scripts/ci/linux-packages.sh key          prints `key=...` for $GITHUB_OUTPUT. It changes with the runner's image and with the list
#   scripts/ci/linux-packages.sh install TAR  unpacks TAR; without that file installs the packages and writes it
# In the container the list is scripts/release/linux-deps.sh, what the release is built with; it brings Rust and Vulkan too.
set -euo pipefail
cd "$(dirname "$0")/../.."
. /etc/os-release
sudo() { if [ "$(id -u)" = 0 ]; then "$@"; else command sudo "$@"; fi; }
ubuntu() {
  sudo apt-get update
  sudo apt-get install -y --no-install-recommends \
    libwebkit2gtk-4.1-dev libayatana-appindicator3-dev librsvg2-dev libgtk-layer-shell-dev libgtk-3-bin \
    libasound2-dev libdbus-1-dev libssl-dev libxdo-dev libudev-dev \
    libpipewire-0.3-dev libx11-dev libxi-dev libxtst-dev libxkbcommon-dev \
    libwayland-dev clang cmake ninja-build dbus python3-numpy strace squashfs-tools fuse3 tmux
}
# The files that are newer than the file $1. The container is fresh, so there the time an inode changed says it, also for
# files with an old date. On the runner that time is new for all of /opt and /usr/share (their rights are set at boot):
# there it is what the new packages list, and what their scripts wrote. Looking through all of the runner's /usr, with
# its SDKs, takes minutes; these are the places such scripts write to.
written() {
  if [ "$ID" = debian ]; then
    find /usr /etc /opt /var/lib/dpkg /var/lib/dbus -xdev -cnewer "$1" ! -type s \
      ! -path /etc/hosts ! -path /etc/hostname ! -path /etc/resolv.conf ! -path /etc/mtab -print0
  else
    {
      dpkg-query -W | sort | comm -13 "$1.packages" - | cut -f1 | xargs dpkg -L |
        while read -r file; do if [ -L "$file" ] || [ -f "$file" ]; then printf '%s\0' "$file"; fi; done
      sudo find /etc /var/lib/dpkg /var/lib/dbus /usr/bin /usr/sbin /usr/lib/x86_64-linux-gnu \
        /usr/share/{glib-2.0,mime,icons,applications,fonts,dbus-1} -xdev -newer "$1" \( -type f -o -type l \) -print0
    } | sort -zu
  fi
}
case ${1:-} in
  key)
    # What the image already has decides which files an install writes.
    echo "key=packages-$ID-$VERSION_ID-$(cat /var/lib/dpkg/status scripts/ci/linux-packages.sh scripts/release/linux-deps.sh | sha256sum | cut -c1-20)"
    ;;
  install)
    tar=${2:?usage: linux-packages.sh install TAR}
    if [ -f "$tar" ]; then
      sudo tar -xpf "$tar" -C /
      sudo ldconfig
      exit
    fi
    mkdir -p "$(dirname "$tar")"
    before=$(mktemp)
    dpkg-query -W | sort > "$before.packages"
    sleep 0.1
    if [ "$ID" = debian ]; then bash scripts/release/linux-deps.sh; else ubuntu; fi
    written "$before" | sudo tar -C / -cf "$tar" --null --no-recursion -T -
    sudo chmod a+r "$tar"
    ls -l "$tar"
    ;;
  *) sed -n '2,6p' "$0"; exit 2 ;;
esac
