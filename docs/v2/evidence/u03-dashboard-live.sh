#!/usr/bin/env bash
# U0.3 live check: open the dashboard from the tray menu (D-Bus), confirm it renders, close it, and time the
# WebKitWebProcess exit. Needs a running `voiceflow` on Hyprland. Usage: u03-dashboard-live.sh [runs]
set -uo pipefail
runs=${1:-3}
pid=$(pgrep -f '/voiceflow$' | head -1)
svc=$(busctl --user list | awk -v p="$pid" '$2==p && $1 ~ /^:/ {print $1}' | while read -r s; do
  busctl --user tree "$s" 2>/dev/null | grep -q NotificationItem && echo "$s" || true; done | head -1)
obj=$(busctl --user tree "$svc" | grep -o '/org/ayatana/NotificationItem/[a-z_]*' | head -1)
menu="$obj/Menu"
open_id=$(busctl --user call "$svc" "$menu" com.canonical.dbusmenu GetLayout iias -- 0 -1 1 label |
  grep -o '(ia{sv}av) [0-9]* 1 "label" s "Open VoiceFlow"' | awk '{print $2}')
echo "pid=$pid tray=$svc$obj open_id=$open_id"
rss_kb() { ps -o rss= -p "$1" | tr -d ' '; }
webkit_pids() { pgrep -P "$pid" -f WebKitWebProcess || true; }
for i in $(seq 1 "$runs"); do
  busctl --user call "$svc" "$menu" com.canonical.dbusmenu Event isvu "$open_id" clicked s "" 0
  addr=""
  for _ in $(seq 1 50); do
    addr=$(hyprctl clients -j | python3 -c "import json,sys; print(next((c['address'] for c in json.load(sys.stdin) if c['pid']==$pid), ''))")
    [ -n "$addr" ] && break; sleep 0.1
  done
  [ -n "$addr" ] || { echo "run $i: no window"; exit 1; }
  sleep 2
  geom=$(hyprctl clients -j | python3 -c "import json,sys; c=next(c for c in json.load(sys.stdin) if c['address']=='$addr'); print(f\"{c['at'][0]},{c['at'][1]} {c['size'][0]}x{c['size'][1]}\")")
  shot=/tmp/vf-u03-run$i.png
  grim -g "$geom" "$shot"
  verdict=$(python3 -I -c "
from PIL import Image, ImageStat
im = Image.open('$shot').convert('L').crop((0, 0, 420, 250)); st = ImageStat.Stat(im)
dark = sum(1 for p in im.get_flattened_data() if p < 80)
print(f'stddev={st.stddev[0]:.1f} dark_px={dark}', 'RENDERED' if st.stddev[0] > 5 and dark > 200 else 'BLANK')")
  wk=$(webkit_pids | tr '\n' ' ')
  wk_rss=0; for p in $wk; do wk_rss=$((wk_rss + $(rss_kb "$p"))); done
  echo "run $i: $verdict main_rss_kb=$(rss_kb "$pid") webkit_pids=[$wk] webkit_rss_kb=$wk_rss"
  t0=$(date +%s%N)
  hyprctl dispatch "hl.dsp.window.close({ window = \"address:$addr\" })" >/dev/null
  gone=""
  for _ in $(seq 1 100); do
    alive=0; for p in $wk; do kill -0 "$p" 2>/dev/null && alive=1; done
    [ "$alive" = 0 ] && { gone=$(( ($(date +%s%N) - t0) / 1000000 )); break; }; sleep 0.05
  done
  echo "run $i: webkit exit after close: ${gone:-TIMEOUT>5000} ms; main_rss_kb=$(rss_kb "$pid")"
  sleep 1
done
sleep 3
echo "idle main_rss_kb (no window): $(rss_kb "$pid"); children: $(pgrep -P "$pid" -a | awk '{print $2}' | xargs -n1 basename 2>/dev/null | tr '\n' ' ')"
