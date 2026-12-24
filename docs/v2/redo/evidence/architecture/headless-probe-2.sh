#!/usr/bin/env bash
# Two workers during a meeting job: memory, dictation tail under contention, and a job orphaned by a crash.
set -uo pipefail
R=/data/voiceflow-v2/wt/next; V=$R/scripts/vf-agent
export VF_AGENT_BIN=${VF_AGENT_BIN:-/data/voiceflow-v2/target/lead/debug/voiceflow}
JFK=/data/voiceflow-v2/spikes/models/jfk.wav; W=$(mktemp -d /tmp/vf-arch.XXXXXX)
D=$($V start | sed -n 's/^DATA=//p'); export VF_AGENT_DATA=$D; $V call select_model '{"id":"cohere-2-nano-q4"}' >/dev/null
python3 -I - "$JFK" "$W" <<'P'
import sys,wave
j=wave.open(sys.argv[1]); f=j.readframes(j.getnframes())
w=wave.open(sys.argv[2]+"/long.wav","w"); w.setnchannels(1); w.setsampwidth(2); w.setframerate(16000); w.writeframes(f*60); w.close()
P
app=$(sed -n 's/^app=//p' "$D/e2e/pids")
dict() { M=$($V mark); $V ptt start --audio-file $JFK >/dev/null; $V wait AudioFileEnd --since "$M" --timeout 30 >/dev/null; $V ptt stop >/dev/null; $V wait PhaseEvent --contains Idle --since "$M" --timeout 90 >/dev/null; grep -oE "stt done.*" "$D/e2e/app.log" | tail -1 | sed 's/^/  /'; }
echo "### dictation alone (n=3)"; for _ in 1 2 3; do dict; done
id=$($V call recording_import "{\"path\":\"$W/long.wav\"}" | python3 -I -c "import json,sys; print(json.load(sys.stdin)['ok']['id'])")
$V call recording_transcribe "{\"id\":$id,\"model\":null}" >/dev/null; sleep 3
echo "### both workers during an 11 min file job (kB: Rss Pss Pss_Anon Pss_File Swap)"
for p in $(pgrep -P "$app"); do printf '  %s ' "$p"; awk '/^(Rss|Pss|Pss_Anon|Pss_File|Swap):/{printf "%s ",$2}' /proc/$p/smaps_rollup; echo; done
echo "### dictation while the job runs (n=2)"; dict; dict
echo "  job: $(tail -400 "$D/e2e/events.jsonl" | grep JobEvent | tail -1 | cut -c1-160)"
kill -9 "$app"; sleep 1; $V stop "$D" >/dev/null 2>&1; $V start "$D" | tail -1; sleep 4
echo "### after SIGKILL during the job and a restart"
$V call recordings_list | python3 -I -c "import json,sys; print('  transcript state:', [r['transcript'] for r in json.load(sys.stdin)['ok']])"
echo "  JobEvents since restart: $(grep -c JobEvent "$D/e2e/events.jsonl")"
$V stop "$D"; rm -rf "$W" "$D"
