#!/usr/bin/env bash
# run.sh <config.lua>: a headless Hyprland in a sandbox with no DRM card, input device, D-Bus or host Wayland socket.
cd "$(dirname "$0")"; cfg=$(realpath "$1"); R=$(mktemp -d /tmp/hyprsb.XXXXXX); chmod 700 $R
bwrap --unshare-all --die-with-parent --ro-bind / / --dev /dev --dev-bind /dev/dri/renderD128 /dev/dri/renderD128 --dev-bind /dev/dri/renderD129 /dev/dri/renderD129 \
  --proc /proc --tmpfs /run --tmpfs /tmp --bind $R /run/xdg --tmpfs /home --ro-bind $PWD $PWD --clearenv --setenv PATH /usr/bin --setenv HOME /tmp --setenv XDG_RUNTIME_DIR /run/xdg \
  ${VF_HOTKEY:+--setenv VF_HOTKEY 1} --setenv HYPRLAND_NO_RT 1 --setenv HYPRLAND_NO_SD_NOTIFY 1 --setenv HYPRLAND_NO_SD_VARS 1 \
  --setenv VF_RENDER ${VF_RENDER:-/dev/dri/renderD129} bash -c "LD_PRELOAD=$PWD/shim.so Hyprland --config $cfg >/run/xdg/log 2>&1 & for i in \$(seq 100); do s=\$(ls /run/xdg/wayland-? 2>/dev/null); [ -n \"\$s\" ] && break; sleep .1; done; sleep 2; WAYLAND_DISPLAY=\$(basename \$s) $PWD/client; hyprctl --instance 0 binds 2>/dev/null | head -0"
rc=$?; [ -n "${KEEPLOG:-}" ] && tail -40 $R/log; rm -rf $R; exit $rc
