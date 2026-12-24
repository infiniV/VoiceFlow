#!/usr/bin/env bash
# land.sh <landed binary>: what reaches a terminal in the sandboxed Hyprland, for each disturbance.
cd "$(dirname "$0")"; cfg=$PWD/f-hotkey-protocol.lua; BIN=$(realpath "$1"); R=$(mktemp -d /tmp/hyprsb.XXXXXX); chmod 700 $R
bwrap --unshare-all --die-with-parent --ro-bind / / --dev /dev --dev-bind /dev/dri/renderD128 /dev/dri/renderD128 --dev-bind /dev/dri/renderD129 /dev/dri/renderD129 \
  --proc /proc --tmpfs /run --tmpfs /tmp --bind $R /run/xdg --tmpfs /home --ro-bind $PWD $PWD --ro-bind $BIN $BIN --clearenv --setenv VF_SANDBOX 1 --setenv VF_REPRO $PWD --setenv PATH /usr/bin --setenv HOME /tmp --setenv XDG_RUNTIME_DIR /run/xdg \
  ${VF_HOTKEY:+--setenv VF_HOTKEY 1} --setenv HYPRLAND_NO_RT 1 --setenv HYPRLAND_NO_SD_NOTIFY 1 --setenv HYPRLAND_NO_SD_VARS 1 \
  --setenv VF_RENDER ${VF_RENDER:-/dev/dri/renderD129} bash -c "LD_PRELOAD=$PWD/shim.so Hyprland --config $cfg >/run/xdg/log 2>&1 & for i in \$(seq 100); do s=\$(ls /run/xdg/wayland-? 2>/dev/null); [ -n \"\$s\" ] && break; sleep .1; done; sleep 2; export HYPRLAND_INSTANCE_SIGNATURE=\$(ls /run/xdg/hypr | head -1); hyprctl output create headless VF >/dev/null; sleep 1; WAYLAND_DISPLAY=\$(basename \$s) $BIN; hyprctl --instance 0 binds 2>/dev/null | head -0"
rc=$?; [ -n "${KEEPLOG:-}" ] && tail -40 $R/log; rm -rf $R; exit $rc
