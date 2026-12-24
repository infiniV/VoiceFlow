#!/usr/bin/env bash
# Failure-path probe on a headless e2e instance (scripts/vf-agent). Nothing on screen; fresh /tmp data dirs.
set -uo pipefail
R=/data/voiceflow-v2/wt/next; V=$R/scripts/vf-agent
export VF_AGENT_BIN=${VF_AGENT_BIN:-/data/voiceflow-v2/target/lead/debug/voiceflow}
JFK=/data/voiceflow-v2/spikes/models/jfk.wav
W=$(mktemp -d /tmp/vf-arch.XXXXXX)
python3 -I - "$JFK" "$W" <<'P'
import sys,wave,random,struct
j=wave.open(sys.argv[1]); p=j.getparams(); f=j.readframes(p.nframes)
print("jfk",p)
w=wave.open(sys.argv[2]+"/noise9s.wav","w"); w.setnchannels(1); w.setsampwidth(2); w.setframerate(16000)
random.seed(1); w.writeframes(b"".join(struct.pack("<h",random.randint(-60,60)) for _ in range(16000*9))); w.close()
P
j() { python3 -I -c "import json,sys; d=json.load(sys.stdin); $1"; }
hist() { $V call history_list '{"query":{"search":null,"offset":0,"limit":0}}' | j "print('  history rows:', d['ok']['total'], [ (r['audio_ms'], len(r['pasted'])) for r in d['ok']['items']])"; }
idle() { $V wait PhaseEvent --contains Idle --since "$1" --timeout 60 >/dev/null || echo "  (no Idle event)"; }
setk() { $V call get_settings | python3 -I -c "
import json,sys; s=json.load(sys.stdin)['ok']
$1
print(json.dumps({'settings':s}))" >"$W/s.json"; $V call set_settings "$(cat "$W/s.json")" >/dev/null; }
new() { D=$($V start | sed -n 's/^DATA=//p'); export VF_AGENT_DATA=$D; ln -s /data/voiceflow-v2/features/models/gigaam-v4-e2e-rnnt-Q8_0.gguf "$D/models/"; $V call select_model '{"id":"cohere-2-nano-q4"}' >/dev/null; }

echo "### 1 control: jfk 11 s"
new; echo "data $D"
M=$($V mark); $V ptt start --audio-file $JFK >/dev/null; $V wait AudioFileEnd --since "$M" --timeout 30 >/dev/null; $V ptt stop >/dev/null; idle "$M"; hist
echo "### 1b idle memory, model loaded (kB: Rss Pss Pss_Anon Pss_File Swap)"
app=$(sed -n 's/^app=//p' "$D/e2e/pids")
for p in $app $(pgrep -P "$app"); do printf '  %s: ' "$(tr '\0' ' ' </proc/$p/cmdline | cut -c1-90)"; awk '/^(Rss|Pss|Pss_Anon|Pss_File|Swap):/{printf "%s ",$2}' /proc/$p/smaps_rollup; echo; done

echo "### 2 low noise 9 s, keep_audio on"
setk "s['history']['keep_audio']=True"
M=$($V mark); $V ptt start --audio-file "$W/noise9s.wav" >/dev/null; $V wait AudioFileEnd --since "$M" --timeout 30 >/dev/null; $V ptt stop >/dev/null; idle "$M"; hist
echo "  audio files: $(ls "$D/audio" | wc -l); events: $(tail -n +$((M+1)) "$D/e2e/events.jsonl" | python3 -I -c "
import sys,json
print([ (e['event'], e['payload'] if isinstance(e['payload'],str) else list(e['payload'])[0]) for e in map(json.loads,sys.stdin) if e['event'] in('PhaseEvent','DeliveredEvent')])")"

echo "### 3 stt-worker killed mid-recording"
M=$($V mark); $V ptt start --audio-file $JFK >/dev/null; sleep 6
pid=$($V call stt_worker_pids | j "print(d['ok']['dictation'])"); kill -9 "$pid"
$V wait AudioFileEnd --since "$M" --timeout 30 >/dev/null; $V ptt stop >/dev/null; idle "$M"; hist
grep -E "finish failed|stt done|dictation .* saved" "$D/e2e/app.log" | tail -3 | sed 's/^/  /'

echo "### 4 another model selected mid-recording"
M=$($V mark); $V ptt start --audio-file $JFK >/dev/null; sleep 5
$V call select_model '{"id":"gigaam-v4-q8"}' >/dev/null
$V wait AudioFileEnd --since "$M" --timeout 30 >/dev/null; $V ptt stop >/dev/null; idle "$M"; hist
grep -E "stt failed|stt done" "$D/e2e/app.log" | tail -1 | sed 's/^/  /'; echo "  audio files: $(ls "$D/audio" | wc -l)"
$V call select_model '{"id":"cohere-2-nano-q4"}' >/dev/null

echo "### 5 compute changed Auto -> Cpu in settings: does the engine reload?"
a=$($V call stt_worker_pids); setk "s['stt']['compute']='Cpu'"; sleep 3; echo "  before $a after $($V call stt_worker_pids)"

echo "### 6 app killed (SIGKILL) 8 s into a recording, then restarted on the same data dir"
$V ptt start --audio-file $JFK >/dev/null; sleep 8; kill -9 "$app"; sleep 1
echo "  files newer than the start under data dir:"; find "$D" -newer "$W/s.json" -type f ! -path '*/e2e/*' ! -path '*/logs/*' -printf '    %P %s\n'
$V stop "$D" >/dev/null 2>&1; $V start "$D" | tail -1; hist
echo "  transcript of the lost take anywhere on disk: $(grep -rl 'ask not' "$D/audio" 2>/dev/null | wc -l) files"

echo "### 7 app killed while a meeting transcript is queued/running; state after restart"
$V call select_model '{"id":"cohere-2-nano-q4"}' >/dev/null
python3 -I - "$JFK" "$W" <<'P'
import sys,wave
j=wave.open(sys.argv[1]); f=j.readframes(j.getnframes())
w=wave.open(sys.argv[2]+"/long.wav","w"); w.setnchannels(1); w.setsampwidth(2); w.setframerate(16000); w.writeframes(f*20); w.close()
P
id=$($V call recording_import "{\"path\":\"$W/long.wav\"}" | j "print(d['ok']['id'])")
$V call recording_transcribe "{\"id\":$id,\"model\":null}" >/dev/null; sleep 2
echo "  worker pids during the job: $($V call stt_worker_pids)"
app=$(sed -n 's/^app=//p' "$D/e2e/pids")
echo "  rss of both workers (kB: Rss Pss Pss_Anon Pss_File Swap)"; for p in $(pgrep -P "$app"); do printf '    %s ' "$p"; awk '/^(Rss|Pss|Pss_Anon|Pss_File|Swap):/{printf "%s ",$2}' /proc/$p/smaps_rollup; echo; done
kill -9 "$app"; sleep 1; $V stop "$D" >/dev/null 2>&1; $V start "$D" | tail -1; sleep 3
$V call recordings_list | j "print('  transcript state after restart:', [r['transcript'] for r in d['ok']])"
cp "$D/e2e/app.log" "$W/app.log"
$V stop "$D"; echo "scratch: $W $D"
