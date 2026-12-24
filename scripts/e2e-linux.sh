#!/usr/bin/env bash
# W2 live loop on a real Hyprland session (PLAN U2.runtime): dictate the JFK clip into foot, learn from a history
# edit, dictate again, then record a meeting (mic + loopback) and transcribe it.
#
# Env:
#   VF_E2E_PROFILE     cargo profile: dev (default) or release-fast (perf numbers)
#   VF_E2E_SKIP_BUILD  1 = reuse the existing binary
#   VF_E2E_STEPS       steps to run, default "1 2 3 4"
#   VF_E2E_KEEP        1 = keep the temp data dir
#   VF_E2E_RESULTS     results root, default /tmp/vf-e2e-results
#   VF_E2E_COMPUTE     cpu (default) or gpu: gpu builds with `vulkan` and sets stt.compute = Gpu before the model loads
# Exit 0 only when every required predicate passes. NOT VERIFIED predicates do not fail the run.
#
# `e2e-linux.sh dashboard`: the daily-driver check instead. Builds without `e2e` (profile from VF_E2E_PROFILE,
# default release-fast), launches it on a temp data dir (the v1 import gives it real history), clicks the tray's
# "Open VoiceFlow" over dbusmenu, checks the Home page rendered and its commands (history_list, stats) answered,
# then closes the window and checks it is destroyed.
set -uo pipefail
MODE=${1:-loop}
[ "$MODE" = dashboard ] && VF_E2E_PROFILE=${VF_E2E_PROFILE:-release-fast}
ROOT=$(cd "$(dirname "$0")/.." && pwd)
PROFILE=${VF_E2E_PROFILE:-dev}
STEPS=${VF_E2E_STEPS:-"1 2 3 4"}
export CARGO_TARGET_DIR=${CARGO_TARGET_DIR:-/data/voiceflow-v2/target/runtime}
JFK=/data/voiceflow-v2/spikes/models/jfk.wav
SPEECH_MODEL=/data/voiceflow-v2/spikes/models/cohere-nano-Q4_K_M.gguf
VAD_MODEL=/data/voiceflow-v2/evidence/stt/models/silero-vad-v6.2-F32.gguf
MODEL_ID=cohere-2-nano-q4
SENTENCE="and so my fellow americans ask not what your country can do for you ask what you can do for your country"
FOOT_OUT=/tmp/vf-e2e.txt

RUN_ID=$(date +%Y%m%d-%H%M%S)-$$
RES=${VF_E2E_RESULTS:-/tmp/vf-e2e-results}/$RUN_ID
mkdir -p "$RES"
SUMMARY=$RES/summary.txt
: >"$SUMMARY"
FAILED=0
APP_PID="" FOOT_PID="" FOOT_ADDR="" PLAY_PID="" WATCH_PID=""
CURSOR0=$(hyprctl cursorpos 2>/dev/null | tr -d ' ')

say() { echo "$*" | tee -a "$SUMMARY"; }
pred() { # pred <PASS|FAIL|NOT VERIFIED> <name> [detail]
  say "$1 $2${3:+ :: $3}"
  [ "$1" = FAIL ] && FAILED=1
  return 0
}
norm() { python3 -I -c 'import re,sys; print(" ".join(re.sub(r"[^a-z0-9 ]+"," ",sys.stdin.read().lower()).split()))'; }

cleanup() {
  [ -n "$WATCH_PID" ] && kill "$WATCH_PID" 2>/dev/null
  [ -n "$PLAY_PID" ] && kill "$PLAY_PID" 2>/dev/null
  if [ -n "$FOOT_ADDR" ]; then
    hyprctl dispatch "hl.dsp.window.close({ window = \"address:$FOOT_ADDR\" })" >/dev/null 2>&1
  fi
  [ -n "$FOOT_PID" ] && { sleep 0.3; kill "$FOOT_PID" 2>/dev/null; }
  [ -n "$CURSOR0" ] && hyprctl dispatch "hl.dsp.cursor.move({ x = ${CURSOR0%,*}, y = ${CURSOR0#*,} })" >/dev/null 2>&1
  if [ -n "$APP_PID" ] && kill -0 "$APP_PID" 2>/dev/null; then
    kill "$APP_PID" 2>/dev/null
    for _ in $(seq 1 30); do kill -0 "$APP_PID" 2>/dev/null || break; sleep 0.1; done
    kill -9 "$APP_PID" 2>/dev/null
  fi
  pkill -f "$BIN stt-worker" 2>/dev/null
  [ "${VF_E2E_KEEP:-0}" = 1 ] || rm -rf "${DATA:-/nonexistent-vf}"
  say "results: $SUMMARY"
}

FEATURES=e2e,custom-protocol
COMPUTE=${VF_E2E_COMPUTE:-cpu}
[ "$COMPUTE" = gpu ] && FEATURES=$FEATURES,vulkan
[ "$MODE" = dashboard ] && FEATURES=custom-protocol
LAYER_LIB=0
pkg-config --modversion gtk-layer-shell-0 >/dev/null 2>&1 && { LAYER_LIB=1; FEATURES=$FEATURES,layer-shell; }
case $PROFILE in dev) BIN=$CARGO_TARGET_DIR/debug/voiceflow ;; *) BIN=$CARGO_TARGET_DIR/$PROFILE/voiceflow ;; esac
trap cleanup EXIT

if pgrep -x voiceflow >/dev/null; then
  pred FAIL preflight "another voiceflow instance is running (single instance would take our commands)"
  exit 1
fi
if [ "${VF_E2E_SKIP_BUILD:-0}" != 1 ]; then
  [ -f "$ROOT/app/dist/index.html" ] || pnpm -C "$ROOT/app" build >"$RES/pnpm.log" 2>&1 ||
    { pred FAIL build "pnpm build (see $RES/pnpm.log)"; exit 1; }
  (cd "$ROOT" && cargo build -p voiceflow --profile "$PROFILE" --features "$FEATURES") >"$RES/build.log" 2>&1 ||
    { pred FAIL build "cargo build (see $RES/build.log)"; exit 1; }
fi
[ -x "$BIN" ] || { pred FAIL build "no binary at $BIN"; exit 1; }

DATA=$(mktemp -d /tmp/vf-e2e-data.XXXXXX)
export VOICEFLOW_DATA_DIR=$DATA
mkdir -p "$DATA/models"
ln -s "$SPEECH_MODEL" "$DATA/models/cohere-transcribe-2.0-nano-Q4_K_M.gguf"
ln -s "$VAD_MODEL" "$DATA/models/silero-vad-v6.2-F32.gguf"
say "run $RUN_ID profile=$PROFILE bin=$BIN data=$DATA"

# call <command> <json-args> [timeout_s]: runs the command in the app, prints the JSON reply.
CALLN=0
call() {
  CALLN=$((CALLN + 1))
  local out=$RES/call-$CALLN-$1.json
  "$BIN" e2e call "$1" "$2" --out "$out" >/dev/null 2>&1
  for _ in $(seq 1 $((${3:-20} * 10))); do [ -f "$out" ] && break; sleep 0.1; done
  [ -f "$out" ] && cat "$out" || echo '{"err":{"code":"timeout","message":"no reply"}}'
}
jq_py() { python3 -I -c "import json,sys; d=json.load(sys.stdin); $1"; }
active_addr() { hyprctl activewindow -j | jq_py 'print(d.get("address",""))'; }

if [ "$MODE" = dashboard ]; then
  VOICEFLOW_LOG=debug "$BIN" >"$RES/app.log" 2>&1 &
  APP_PID=$!
  for _ in $(seq 1 300); do grep -q "tray-ready" "$RES/app.log" && break; sleep 0.1; done
  grep -q "tray-ready" "$RES/app.log" && pred PASS dash.launch "$(grep -o 'tray-ready.*' "$RES/app.log" | head -1)" ||
    { pred FAIL dash.launch "no tray-ready"; exit 1; }
  sleep 1
  svc=$(busctl --user list | awk -v p="$APP_PID" '$2==p && $1 ~ /^:/ {print $1}' | while read -r s; do
    busctl --user tree "$s" 2>/dev/null | grep -q NotificationItem && echo "$s" || true; done | head -1)
  obj=$(busctl --user tree "$svc" 2>/dev/null | grep -o '/org/ayatana/NotificationItem/[a-z_]*' | head -1)
  open_id=$(busctl --user call "$svc" "$obj/Menu" com.canonical.dbusmenu GetLayout iias -- 0 -1 1 label |
    grep -o '(ia{sv}av) [0-9]* 1 "label" s "Open VoiceFlow"' | awk '{print $2}')
  [ -n "$open_id" ] && pred PASS dash.tray_menu "$svc$obj item $open_id" || { pred FAIL dash.tray_menu "no Open item"; exit 1; }
  busctl --user call "$svc" "$obj/Menu" com.canonical.dbusmenu Event isvu "$open_id" clicked s "" 0
  addr=""
  for _ in $(seq 1 100); do
    addr=$(hyprctl clients -j | jq_py "print(next((c['address'] for c in d if c['pid']==$APP_PID), ''))")
    [ -n "$addr" ] && break; sleep 0.1
  done
  [ -n "$addr" ] && pred PASS dash.window_opened "$addr" || { pred FAIL dash.window_opened; exit 1; }
  for _ in $(seq 1 50); do grep -q "history_list:" "$RES/app.log" && grep -q "stats:" "$RES/app.log" && break; sleep 0.2; done
  sleep 1.5
  geom=$(hyprctl clients -j | jq_py "c=next(c for c in d if c['address']=='$addr'); print(f\"{c['at'][0]},{c['at'][1]} {c['size'][0]}x{c['size'][1]}\")")
  grim -g "$geom" "$RES/dashboard.png" 2>/dev/null
  verdict=$(python3 -I -c "
from PIL import Image, ImageStat
im = Image.open('$RES/dashboard.png').convert('L'); st = ImageStat.Stat(im)
print('RENDERED' if st.stddev[0] > 5 else 'BLANK', f'stddev={st.stddev[0]:.1f}')" 2>&1)
  case $verdict in RENDERED*) pred PASS dash.rendered "$verdict ($RES/dashboard.png)" ;; *) pred FAIL dash.rendered "$verdict" ;; esac
  h=$(grep -o "history_list: .*" "$RES/app.log" | head -1); st=$(grep -o "stats: .*" "$RES/app.log" | head -1 | cut -c1-160)
  [ -n "$h" ] && [ -n "$st" ] && pred PASS dash.home_backend_data "$h; $st" || pred FAIL dash.home_backend_data "history_list/stats not answered"
  hyprctl dispatch "hl.dsp.window.close({ window = \"address:$addr\" })" >/dev/null
  sleep 1.5
  left=$(hyprctl clients -j | jq_py "print(sum(1 for c in d if c['pid']==$APP_PID))")
  wk=$(pgrep -P "$APP_PID" -f WebKitWebProcess | wc -l)
  [ "$left" = 0 ] && [ "$wk" = 0 ] && pred PASS dash.closed_and_destroyed "no window, no WebKitWebProcess" ||
    pred FAIL dash.closed_and_destroyed "windows=$left webkit=$wk"
  kill -0 "$APP_PID" && pred PASS dash.app_survives_close "tray app still running, rss_kb=$(ps -o rss= -p "$APP_PID" | tr -d ' ')" || pred FAIL dash.app_survives_close
  [ "$FAILED" = 0 ] && say "DASHBOARD PASS" || say "DASHBOARD FAIL"
  exit "$FAILED"
fi

t_launch=$(date +%s%N)
"$BIN" >"$RES/app.log" 2>&1 &
APP_PID=$!
for _ in $(seq 1 300); do grep -q "tray-ready" "$RES/app.log" && break; kill -0 "$APP_PID" 2>/dev/null || break; sleep 0.1; done
if grep -q "tray-ready" "$RES/app.log"; then
  pred PASS launch "$(grep -o 'tray-ready.*' "$RES/app.log" | head -1); wall $((($(date +%s%N) - t_launch) / 1000000)) ms"
else
  pred FAIL launch "no tray-ready line (see $RES/app.log)"; exit 1
fi

# The v1 import here carries show_popup=false; the overlay predicate needs the overlay on. Compute is set before the
# model loads so the first load already uses the requested backend.
CP=$([ "$COMPUTE" = gpu ] && echo Gpu || echo Cpu)
cur=$(call get_settings '{}')
new=$(echo "$cur" | jq_py "s=d['ok']; s['ui']['overlay']=True; s['stt']['compute']='$CP'; print(json.dumps({'settings': s}))")
r=$(call set_settings "$new" 60)
echo "$r" | grep -q '"ok"' && say "INFO settings: ui.overlay=true stt.compute=$CP" || say "INFO set_settings failed: $r"

r=$(call select_model "{\"id\":\"$MODEL_ID\"}" 60)
echo "$r" | grep -q '"ok"' && pred PASS select_model "$MODEL_ID loaded" || { pred FAIL select_model "$r"; exit 1; }
say "INFO backend: $(grep -o 'stt model loaded: .*' "$RES/app.log" | tail -1)"

overlay_probe() { hyprctl layers -j | python3 -I -c "
import json,sys; pid=$APP_PID; d=json.load(sys.stdin)
hits=[l for m in d.values() for lv in m.get('levels',{}).values() for l in lv if l.get('pid')==pid]
print(1 if hits else 0)"; }

dictate() { # dictate <label>: one hold of the JFK clip; prints the new text in foot
  local before; before=$(stat -c %s "$FOOT_OUT")
  "$BIN" ptt start --audio-file "$JFK" >/dev/null 2>&1
  for _ in $(seq 1 22); do [ "$(overlay_probe)" = 1 ] && : >"$RES/overlay-seen"; sleep 0.5; done
  if [ "$(active_addr)" != "$FOOT_ADDR" ]; then
    # Something else took focus (follow_mouse, another app): cancel rather than paste into someone's window.
    "$BIN" ptt cancel >/dev/null 2>&1
    echo "[cancelled: focus left foot]"
    return
  fi
  "$BIN" ptt stop >/dev/null 2>&1
  local last=-1 now
  for _ in $(seq 1 100); do
    now=$(stat -c %s "$FOOT_OUT")
    [ "$now" -gt "$before" ] && [ "$now" = "$last" ] && break
    last=$now; sleep 0.2
  done
  tail -c +$((before + 1)) "$FOOT_OUT"
}

if [[ " $STEPS " == *" 1 "* ]]; then
  : >"$FOOT_OUT"
  foot -a vf-e2e -T vf-e2e -e sh -c "stty -icanon; exec cat > $FOOT_OUT" >/dev/null 2>&1 &
  FOOT_PID=$!
  for _ in $(seq 1 50); do
    FOOT_ADDR=$(hyprctl clients -j | jq_py "print(next((c['address'] for c in d if c['pid']==$FOOT_PID), ''))")
    [ -n "$FOOT_ADDR" ] && break; sleep 0.1
  done
  [ -n "$FOOT_ADDR" ] || { pred FAIL foot "no foot window"; exit 1; }
  sleep 0.3
  # follow_mouse would hand focus to whatever sits under the cursor, so put the cursor on foot first.
  centre=$(hyprctl clients -j | jq_py "c=next(c for c in d if c['address']=='$FOOT_ADDR'); print(c['at'][0]+c['size'][0]//2, c['at'][1]+c['size'][1]//2)")
  hyprctl dispatch "hl.dsp.cursor.move({ x = ${centre% *}, y = ${centre#* } })" >/dev/null
  hyprctl dispatch "hl.dsp.focus({ window = \"address:$FOOT_ADDR\" })" >/dev/null
  sleep 0.5
  [ "$(active_addr)" = "$FOOT_ADDR" ] && pred PASS step1.foot_focused "$FOOT_ADDR" || pred FAIL step1.foot_focused "active $(active_addr)"
  ( while :; do
      w=$(hyprctl activewindow -j | jq_py 'print(d.get("address",""), d.get("pid",""), d.get("class",""))')
      [ "${w%% *}" != "$FOOT_ADDR" ] && echo "$(date +%T.%N) $w$([ "$(echo "$w" | cut -d" " -f2)" = "$APP_PID" ] && echo " (VoiceFlow window)")"
      sleep 0.2
    done ) >"$RES/focus-changes.txt" 2>/dev/null &
  WATCH_PID=$!
fi

if [[ " $STEPS " == *" 2 "* ]]; then
  text1=$(dictate first)
  printf '%s' "$text1" >"$RES/paste1.txt"
  if [ "$(printf '%s' "$text1" | norm)" = "$SENTENCE" ]; then
    pred PASS step2.jfk_pasted "\"$(printf '%s' "$text1" | sed 's/^ *//')\""
  else
    pred FAIL step2.jfk_pasted "got \"$text1\""
  fi
  overlay=$(call get_capabilities '{}' | jq_py 'print(d["ok"]["caps"]["overlay"])')
  if [ "$LAYER_LIB" = 1 ]; then
    [ -f "$RES/overlay-seen" ] && pred PASS step2.overlay_layer_surface "namespace voiceflow-overlay, pid $APP_PID" || pred FAIL step2.overlay_layer_surface "no layer with the app pid (caps.overlay=$overlay)"
  else
    pred "NOT VERIFIED" step2.overlay_layer_surface "gtk-layer-shell not installed (caps.overlay=$overlay), so no overlay window is created; tray tooltip shows the phase"
  fi
  [ "$(active_addr)" = "$FOOT_ADDR" ] && [ ! -s "$RES/focus-changes.txt" ] &&
    pred PASS step2.focus_stayed_on_foot || pred FAIL step2.focus_stayed_on_foot "$(head -1 "$RES/focus-changes.txt") ($(wc -l <"$RES/focus-changes.txt") samples off foot)"
  hist=$(call history_list '{"query":{"search":null,"offset":0,"limit":0}}')
  echo "$hist" >"$RES/history1.json"
  row=$(echo "$hist" | jq_py '
r=d.get("ok",{}); it=[x for x in r.get("items",[]) if x.get("stt_model")=="'$MODEL_ID'"]
x=it[0] if it else {}
keys=["audio_ms","t_stt_ms","t_tail_ms","t_rules_ms","t_llm_ms","t_paste_ms"]
print(len(it), " ".join(f"{k}={x.get(k)}" for k in keys), "release_to_paste_ms=%s" % ((x.get("t_tail_ms") or 0)+(x.get("t_rules_ms") or 0)+(x.get("t_paste_ms") or 0)), "delivery=%s" % json.dumps(x.get("delivery")))')
total=${row%% *}
if [ "$total" = 1 ] && echo "$row" | grep -q 't_tail_ms=[0-9]' && echo "$row" | grep -q 'audio_ms=[1-9]' && echo "$row" | grep -q 't_paste_ms=[1-9]'; then
    pred PASS step2.dictation_row "$row"
  else
    pred FAIL step2.dictation_row "$row"
  fi
fi

if [[ " $STEPS " == *" 3 "* ]]; then
  edit=$(echo "$hist" | jq_py '
x=[x for x in d["ok"]["items"] if x["stt_model"]=="'$MODEL_ID'"][0]; print(json.dumps({"id": x["id"], "fin": x["pasted"].replace("Americans","Amerikans")}))')
  learned=$(call history_edit "$edit")
  echo "$learned" >"$RES/learned.json"
  echo "$learned" | grep -q 'Amerikans' && pred PASS step3.history_edit_learned "$(echo "$learned" | jq_py 'print([(e["heard_as"], e["term"], e["status"]) for e in d.get("ok",[])])')" ||
    pred FAIL step3.history_edit_learned "$learned"
  text2=$(dictate second)
  printf '%s' "$text2" >"$RES/paste2.txt"
  printf '%s' "$text2" | grep -q "Amerikans" && pred PASS step3.second_paste_learned "\"$(printf '%s' "$text2" | sed 's/^ *//')\"" ||
    pred FAIL step3.second_paste_learned "got \"$text2\""
  [ "$(active_addr)" = "$FOOT_ADDR" ] && [ ! -s "$RES/focus-changes.txt" ] &&
    pred PASS step3.focus_stayed_on_foot || pred FAIL step3.focus_stayed_on_foot "$(head -1 "$RES/focus-changes.txt") ($(wc -l <"$RES/focus-changes.txt") samples off foot)"
  row2=$(call history_list '{"query":{"search":null,"offset":0,"limit":1}}' | jq_py '
x=d["ok"]["items"][0]; print(" ".join(f"{k}={x.get(k)}" for k in ["audio_ms","t_stt_ms","t_tail_ms","t_rules_ms","t_llm_ms","t_paste_ms"]), "release_to_paste_ms=%s" % (x["t_tail_ms"]+x["t_rules_ms"]+x["t_paste_ms"]))')
  say "INFO step3.dictation_row $row2"
fi

[ -n "$WATCH_PID" ] && { kill "$WATCH_PID" 2>/dev/null; WATCH_PID=""; }

rss() { ps -o rss= -p "$1" 2>/dev/null | tr -d ' '; }
pids=$(call stt_worker_pids '{}')
dpid=$(echo "$pids" | jq_py 'print(d["ok"]["dictation"] or "")')
say "INFO rss_kb app=$(rss "$APP_PID") stt_worker=${dpid:+$(rss "$dpid")} (pid ${dpid:-none})"

if [[ " $STEPS " == *" 4 "* ]]; then
  devs=$(call list_devices '{}')
  echo "$devs" >"$RES/devices.json"
  sel=$(echo "$devs" | jq_py '
ds=d.get("ok",[])
mics=[x for x in ds if x["kind"]=="Mic"]
mic=next((x for x in mics if "alsa_input.pci-0000_07_00.6" in x["key"] or "alsa_input.pci-0000_07_00.6" in x["name"]), None) or next((x for x in mics if "watch" not in x["name"].lower()), None)
lbs=[x for x in ds if x["kind"]=="Loopback"]
lb=next((x for x in lbs if x["is_default"]), lbs[0] if lbs else None)
print(json.dumps({"mic": mic and mic["key"], "loopback": lb and lb["key"]}))')
  say "INFO step4.sources $sel"
  r=$(call meeting_start "$sel" 30)
  echo "$r" >"$RES/meeting_start.json"
  rid=$(echo "$r" | jq_py 'print(d.get("ok",""))')
  if [ -z "$rid" ]; then
    pred FAIL step4.meeting_start "$r"
  else
    sleep 1
    pw-play "$JFK" >/dev/null 2>&1 &
    PLAY_PID=$!
    sleep 14
    wait "$PLAY_PID" 2>/dev/null; PLAY_PID=""
    stop=$(call meeting_stop '{}' 30)
    echo "$stop" >"$RES/meeting_stop.json"
    wav=$(echo "$stop" | jq_py 'print(d["ok"]["audio_path"])' 2>/dev/null)
    info=$(python3 -I -c "import wave,sys; w=wave.open(sys.argv[1]); print(w.getnchannels(), w.getframerate(), w.getnframes()*1000//w.getframerate())" "$wav" 2>&1)
    [ "${info%% *}" = 2 ] && pred PASS step4.stereo_wav "$wav channels/rate/ms=$info" || pred FAIL step4.stereo_wav "$wav $info"
    tr=$(call recording_transcribe "{\"id\":$rid,\"model\":null}" 60)
    echo "$tr" | grep -q '"ok"' || pred FAIL step4.transcribe_started "$tr"
    state=""
    for _ in $(seq 1 120); do
      det=$(call recording_get "{\"id\":$rid}")
      state=$(echo "$det" | jq_py 'print(json.dumps(d["ok"]["recording"]["transcript"]))')
      case $state in '"Done"' | *Failed*) break ;; esac
      sleep 1
    done
    echo "$det" >"$RES/recording.json"
    them=$(echo "$det" | jq_py 'print(" ".join(s["text"] for s in d["ok"]["segments"] if s["speaker"]=="Them"))')
    me=$(echo "$det" | jq_py 'print(" ".join(s["text"] for s in d["ok"]["segments"] if s["speaker"]=="Me"))')
    say "INFO step4.transcript state=$state them=\"$them\" me=\"$me\""
    ratio=$(python3 -I -c "
import difflib,re,sys
n=lambda s:' '.join(re.sub(r'[^a-z0-9 ]+',' ',s.lower()).split())
print(round(difflib.SequenceMatcher(None, n(sys.argv[1]), n(sys.argv[2])).ratio(), 3))" "$them" "$SENTENCE")
    if [ "$state" = '"Done"' ] && python3 -c "import sys; sys.exit(0 if float('$ratio') >= 0.9 else 1)"; then
      pred PASS step4.them_segments_have_sentence "similarity=$ratio"
    else
      pred FAIL step4.them_segments_have_sentence "state=$state similarity=$ratio"
    fi
    mpid=$(call stt_worker_pids '{}' | jq_py 'print(d["ok"]["meetings"] or "")')
    say "INFO rss_kb after meeting app=$(rss "$APP_PID") stt_worker=${dpid:+$(rss "$dpid")} meeting_worker=${mpid:+$(rss "$mpid")}"
  fi
fi

grep -E "ERROR|panicked" "$RES/app.log" | head -5 | sed 's/^/INFO app.log: /' | tee -a "$SUMMARY"
[ "$FAILED" = 0 ] && say "E2E PASS" || say "E2E FAIL"
exit "$FAILED"
