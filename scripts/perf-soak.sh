#!/usr/bin/env bash
# U3.e2e soak: one app instance, model loaded, N short dictations into a focused foot window.
# Samples VmRSS/RssAnon/RssFile/RssShmem/PSS of the app and the dictation STT worker: idle after model load, every 10
# dictations, and idle after the run (no window open). Also logs each dictation's release-to-paste from `dictations`.
# Usage: perf-soak.sh <out_dir> [n=100] [clip_s=2.5]
# Env: CARGO_TARGET_DIR (release-fast binary), VF_E2E_COMPUTE cpu|gpu, needs the `e2e` feature in the binary.
set -uo pipefail
OUTD=$1 N=${2:-100} CLIP_S=${3:-2.5}
mkdir -p "$OUTD"
BIN=$CARGO_TARGET_DIR/release-fast/voiceflow
JFK=/data/voiceflow-v2/spikes/models/jfk.wav
CLIP=$OUTD/jfk-${CLIP_S}s.wav
FOOT_OUT=$OUTD/foot.txt
LOG=$OUTD/soak.tsv
python3 -I -c "
import wave,sys
r=wave.open(sys.argv[1]); n=int(r.getframerate()*float(sys.argv[3]))
w=wave.open(sys.argv[2],'wb'); w.setparams(r.getparams()); w.writeframes(r.readframes(n)); w.close()" "$JFK" "$CLIP" "$CLIP_S"

APP_PID="" FOOT_PID="" FOOT_ADDR=""
CURSOR0=$(hyprctl cursorpos 2>/dev/null | tr -d ' ')
cleanup() {
  [ -n "$FOOT_ADDR" ] && hyprctl dispatch "hl.dsp.window.close({ window = \"address:$FOOT_ADDR\" })" >/dev/null 2>&1
  [ -n "$FOOT_PID" ] && { sleep 0.3; kill "$FOOT_PID" 2>/dev/null; }
  [ -n "$CURSOR0" ] && hyprctl dispatch "hl.dsp.cursor.move({ x = ${CURSOR0%,*}, y = ${CURSOR0#*,} })" >/dev/null 2>&1
  [ -n "$APP_PID" ] && { kill "$APP_PID" 2>/dev/null; sleep 1; kill -9 "$APP_PID" 2>/dev/null; }
  pkill -f "$BIN stt-worker" 2>/dev/null
  rm -rf "${DATA:-/nonexistent-vf}"
}
trap cleanup EXIT
pgrep -x voiceflow >/dev/null && { echo "another voiceflow is running"; exit 1; }

DATA=$(mktemp -d /tmp/vf-soak-data.XXXXXX)
export VOICEFLOW_DATA_DIR=$DATA
mkdir -p "$DATA/models"
ln -s /data/voiceflow-v2/spikes/models/cohere-nano-Q4_K_M.gguf "$DATA/models/cohere-transcribe-2.0-nano-Q4_K_M.gguf"
ln -s /data/voiceflow-v2/evidence/stt/models/silero-vad-v6.2-F32.gguf "$DATA/models/silero-vad-v6.2-F32.gguf"

CALLN=0
call() {
  CALLN=$((CALLN + 1))
  local out=$DATA/call-$CALLN.json
  "$BIN" e2e call "$1" "$2" --out "$out" >/dev/null 2>&1
  for _ in $(seq 1 $((${3:-20} * 10))); do [ -f "$out" ] && break; sleep 0.1; done
  [ -f "$out" ] && cat "$out" || echo '{"err":{"code":"timeout"}}'
}
jq_py() { python3 -I -c "import json,sys; d=json.load(sys.stdin); $1"; }
active_addr() { hyprctl activewindow -j | jq_py 'print(d.get("address",""))'; }
mem() { # mem <pid>: VmRSS RssAnon RssFile RssShmem Pss (kB)
  [ -n "$1" ] && [ -r "/proc/$1/status" ] || { echo "- - - - -"; return; }
  local s; s=$(awk '/^(VmRSS|RssAnon|RssFile|RssShmem):/{printf "%s ", $2}' "/proc/$1/status")
  echo "$s$(awk '/^Pss:/{print $2}' "/proc/$1/smaps_rollup")"
}
sample() { # sample <label>
  local wp mp
  wp=$(call stt_worker_pids '{}' | jq_py 'print(d["ok"]["dictation"] or "")')
  mp=$(call stt_worker_pids '{}' | jq_py 'print(d["ok"]["meetings"] or "")')
  printf '%s\t%s\tapp %s\t%s\tworker(%s) %s\tmeeting(%s) %s\n' "$1" "$(cut -d' ' -f1-3 /proc/loadavg)" "$APP_PID" "$(mem "$APP_PID")" \
    "${wp:-none}" "$(mem "$wp")" "${mp:-none}" "$(mem "$mp")" | tee -a "$OUTD/rss.tsv"
}
printf 'label\tload\tapp pid\tVmRSS RssAnon RssFile RssShmem Pss (kB)\tworker\tmeeting\n' >"$OUTD/rss.tsv"

if [ "${EVICT:-0}" = 1 ]; then
  # Without root we cannot drop_caches; posix_fadvise(DONTNEED) evicts the binary's and its libraries' clean pages
  # that no other process has mapped (libraries the desktop already maps stay resident).
  { echo "$BIN"; ldd "$BIN" | grep -o '/[^ ]*'; } | sort -u | python3 -I -c "
import os,sys
n=0
for p in sys.stdin.read().split():
    try:
        fd=os.open(p,os.O_RDONLY); os.posix_fadvise(fd,0,0,os.POSIX_FADV_DONTNEED); os.close(fd); n+=1
    except OSError: pass
print('evicted page cache of', n, 'files')" | tee "$OUTD/evict.txt"
fi
t0=$(date +%s%N)
"$BIN" >"$OUTD/app.log" 2>&1 &
APP_PID=$!
for _ in $(seq 1 1500); do grep -q tray-ready "$OUTD/app.log" && break; sleep 0.01; done
echo "tray-ready: $(grep -o 'tray-ready.*' "$OUTD/app.log") wall_ms=$((($(date +%s%N) - t0) / 1000000))" | tee "$OUTD/launch.txt"
CP=$([ "${VF_E2E_COMPUTE:-cpu}" = gpu ] && echo Gpu || echo Cpu)
cur=$(call get_settings '{}')
call set_settings "$(echo "$cur" | jq_py "s=d['ok']; s['ui']['overlay']=True; s['stt']['compute']='$CP'; print(json.dumps({'settings': s}))")" 60 >/dev/null
call select_model '{"id":"cohere-2-nano-q4"}' 90 | grep -q '"ok"' || { echo "select_model failed"; exit 1; }
sleep 3
sample idle_after_load

: >"$FOOT_OUT"
foot -a vf-soak -T vf-soak -e sh -c "stty -icanon; exec cat > $FOOT_OUT" >/dev/null 2>&1 &
FOOT_PID=$!
for _ in $(seq 1 50); do
  FOOT_ADDR=$(hyprctl clients -j | jq_py "print(next((c['address'] for c in d if c['pid']==$FOOT_PID), ''))")
  [ -n "$FOOT_ADDR" ] && break; sleep 0.1
done
[ -n "$FOOT_ADDR" ] || { echo "no foot window"; exit 1; }
sleep 0.3
centre=$(hyprctl clients -j | jq_py "c=next(c for c in d if c['address']=='$FOOT_ADDR'); print(c['at'][0]+c['size'][0]//2, c['at'][1]+c['size'][1]//2)")
hyprctl dispatch "hl.dsp.cursor.move({ x = ${centre% *}, y = ${centre#* } })" >/dev/null
hyprctl dispatch "hl.dsp.focus({ window = \"address:$FOOT_ADDR\" })" >/dev/null
sleep 0.5

HOLD=$(python3 -c "print(float('$CLIP_S') + 0.5)")
pasted=0 cancelled=0 empty=0
for i in $(seq 1 "$N"); do
  before=$(stat -c %s "$FOOT_OUT")
  "$BIN" ptt start --audio-file "$CLIP" >/dev/null 2>&1
  sleep "$HOLD"
  if [ "$(active_addr)" != "$FOOT_ADDR" ]; then
    "$BIN" ptt cancel >/dev/null 2>&1; cancelled=$((cancelled + 1))
    hyprctl dispatch "hl.dsp.focus({ window = \"address:$FOOT_ADDR\" })" >/dev/null; sleep 0.5; continue
  fi
  "$BIN" ptt stop >/dev/null 2>&1
  last=-1
  for _ in $(seq 1 50); do
    now=$(stat -c %s "$FOOT_OUT")
    [ "$now" -gt "$before" ] && [ "$now" = "$last" ] && break
    last=$now; sleep 0.1
  done
  [ "$(stat -c %s "$FOOT_OUT")" -gt "$before" ] && pasted=$((pasted + 1)) || empty=$((empty + 1))
  [ $((i % 10)) = 0 ] && sample "after_$i"
done
echo "dictations=$N pasted=$pasted empty=$empty cancelled=$cancelled" | tee "$OUTD/counts.txt"

hyprctl dispatch "hl.dsp.window.close({ window = \"address:$FOOT_ADDR\" })" >/dev/null 2>&1; FOOT_ADDR=""
sleep 5
sample idle_after_run
call history_list '{"query":{"search":null,"offset":0,"limit":0}}' >"$OUTD/history.json"
python3 -I -c "
import json,sys
d=json.load(open(sys.argv[1]))['ok']['items']
v=sorted((x['t_tail_ms'] or 0)+(x['t_rules_ms'] or 0)+(x['t_paste_ms'] or 0) for x in d if x.get('stt_model')=='cohere-2-nano-q4')
p=lambda q: v[min(len(v)-1, int(round(q*(len(v)-1))))]
print(f'release_to_paste n={len(v)} p50={p(.5)} p95={p(.95)} min={v[0]} max={v[-1]}')" "$OUTD/history.json" | tee -a "$OUTD/counts.txt"
