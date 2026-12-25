# shellcheck shell=bash
# A meeting from two files, one that cannot be written, and one whose transcript is cut off twice.
open_app

m=$("$A" mark)
r=$(call meeting_start "{\"mic\":\"file:$SILENCE\",\"loopback\":\"file:$JFK\"}")
rid=$(echo "$r" | jq_py 'print(d.get("ok",""))' 2>/dev/null)
if [ -z "$rid" ]; then
  pred FAIL step4.meeting_start "$r"
else
  "$A" wait AudioFileEnd --contains Loopback --since "$m" --timeout 30 >/dev/null || say "INFO loopback file never ended"
  sleep 0.5 # the recorder commits 200 ms behind its clock
  m=$("$A" mark)
  stop=$(call meeting_stop)
  tr=$(call recording_transcribe "{\"id\":$rid,\"model\":null}")
  echo "$tr" | grep -q '"ok"' || pred FAIL step4.transcribe_started "$tr"
  wav=$(echo "$stop" | jq_py 'print(d["ok"]["audio_path"])' 2>/dev/null)
  info=$(python3 -I -c "import wave,sys; w=wave.open(sys.argv[1]); print(w.getnchannels(), w.getframerate(), w.getnframes()*1000//w.getframerate())" "$wav" 2>&1)
  [ "${info%% *}" = 2 ] && pred PASS step4.stereo_wav "$wav channels/rate/ms=$info" || pred FAIL step4.stereo_wav "$wav $info"
  "$A" wait JobEvent --contains Transcribe --contains '"Done"' --since "$m" --timeout 180 >/dev/null ||
    "$A" wait JobEvent --contains Failed --since "$m" --timeout 1 | sed 's/^/INFO /' | tee -a "$SUMMARY"
  # Each accepted job logs two Transcribe Queued events (command + queue) before it runs; a duplicate accepted
  # while the auto job was queued or running would add two more before the first Done.
  queued=$(python3 -I -c "
import json,sys
n=0
for i,l in enumerate(open(sys.argv[1])):
    if i < int(sys.argv[2]) or '\"JobEvent\"' not in l: continue
    p=json.loads(l)['payload']
    if p['kind']!='Transcribe' or p['id']!=int(sys.argv[3]): continue
    if p['state']=='Done': break
    n+=p['state']=='Queued'
print(n)" "$VF_AGENT_DATA/e2e/events.jsonl" "$m" "$rid")
  [ "$queued" -le 2 ] && pred PASS step4.one_transcribe_job "auto-transcribe + Transcribe press: $queued Queued events before Done" ||
    pred FAIL step4.one_transcribe_job "$queued Queued events before the first Done: a duplicate job was accepted"
  det=$(call recording_get "{\"id\":$rid}")
  state=$(echo "$det" | jq_py 'print(json.dumps(d["ok"]["recording"]["transcript"]))')
  them=$(echo "$det" | jq_py 'print(" ".join(s["text"] for s in d["ok"]["segments"] if s["speaker"]=="Them"))')
  me=$(echo "$det" | jq_py 'print(" ".join(s["text"] for s in d["ok"]["segments"] if s["speaker"]=="Me"))')
  say "INFO step4.transcript state=$state them=\"$them\" me=\"$me\""
  ratio=$(python3 -I -c "
import difflib,re,sys
n=lambda s:' '.join(re.sub(r'[^a-z0-9 ]+',' ',s.lower()).split())
print(round(difflib.SequenceMatcher(None, n(sys.argv[1]), n(sys.argv[2])).ratio(), 3))" "$them" "$SENTENCE")
  if [ "$state" = '"Done"' ] && python3 -I -c "import sys; sys.exit(0 if float('$ratio') >= 0.9 else 1)"; then
    pred PASS step4.them_segments_have_sentence "similarity=$ratio"
  else
    pred FAIL step4.them_segments_have_sentence "state=$state similarity=$ratio"
  fi
  ex=$(call recording_export "{\"id\":$rid,\"format\":\"Txt\"}")
  exf=$(echo "$ex" | jq_py 'print(d.get("ok",""))' 2>/dev/null)
  if [ -f "$exf" ] && [ "$(norm <"$exf")" != "" ] && norm <"$exf" | grep -q "ask what you can do for your country"; then
    cp "$exf" "$RES/export.txt"; pred PASS step4.export_txt "$exf"
  else
    pred FAIL step4.export_txt "$ex"
  fi
fi

# A recording that can't be written stops within a second, keeps what it has, and its row says why.
stopped_at_once() { # stopped_at_once <name> <recording id> <state> <ms from the error to the news> <least ms kept>
  local r ms="" got
  for _ in $(seq 50); do r=$(recording "$2"); [ "$(field "$r" state)" = "$3" ] && break; sleep 0.2; done
  ms=$(wav_ms "$(field "$r" audio_path)")
  got="news after $4 ms, state=$(field "$r" state) row_ms=$(field "$r" duration_ms) file_ms=$ms"
  [ "$(field "$r" state)" = "$3" ] && [ "$4" -le 1000 ] && [ "$ms" -ge "$5" ] && [ "$ms" = "$(field "$r" duration_ms)" ] &&
    pred PASS "$1" "$got" || pred FAIL "$1" "$got"
}
m=$("$A" mark); gone=$(start_meeting); sleep 3
t=$(now_ms); rm -rf "$VF_AGENT_DATA/recordings"
"$A" wait MeetingEvent --contains WriteFailed --since "$m" --timeout 10 >/dev/null
stopped_at_once step5.folder_deleted "$gone" WriteFailed $(($(now_ms) - t)) 2500

m=$("$A" mark); full=$(start_meeting)
wav=$(field "$(recording "$full")" audio_path)
# Room for the database and the logs, so the recording is what hits the limit.
limit=$(($(find "$VF_AGENT_DATA" -name models -prune -o -type f ! -name '*.wav' -printf '%s\n' | sort -n | tail -1) + 200000))
prlimit --pid "$(app_pid)" --fsize="$limit:"
# The limit grows with the logs of the steps before, 64 bytes for every ms of recording.
near=0; end=$(($(now_ms) + limit / 64 + 15000))
while [ "$(now_ms)" -lt "$end" ]; do [ "$(stat -c %s "$wav" 2>/dev/null || echo 0)" -ge $((limit - 6400)) ] && near=1 && break; sleep 0.02; done
[ "$near" = 1 ] || say "INFO step5.full_disk never came near the limit, so its time is wrong"
t=$(now_ms)
"$A" wait MeetingEvent --contains OutOfSpace --since "$m" --timeout 10 >/dev/null
t=$(($(now_ms) - t))
prlimit --pid "$(app_pid)" --fsize=unlimited:
stopped_at_once step5.full_disk "$full" OutOfSpace "$t" $((limit / 64 - 300))

# VoiceFlow is killed while it writes a meeting down: once and it starts again by itself, twice and it says so.
crash() {
  kill -9 "$(app_pid)"
  "$A" stop >/dev/null 2>&1
  m=$("$A" mark)
  "$A" start "$VF_AGENT_DATA" >"$RES/restart.txt" 2>&1 || pred FAIL step6.restart "$(tail -1 "$RES/restart.txt")"
}
for _ in $(seq 300); do [[ $(field "$(recording "$full")" transcript) == *Done* && $(field "$(recording "$gone")" transcript) == *Done* ]] && break; sleep 0.4; done
m=$("$A" mark); call recording_transcribe "{\"id\":$full,\"model\":null}" >/dev/null
writing; crash
writing && pred PASS step6.killed_once_resumes || pred FAIL step6.killed_once_resumes "$(recording "$full")"
crash
for _ in $(seq 100); do r=$(field "$(recording "$full")" transcript); [[ $r == *Failed* ]] && break; sleep 0.3; done
[[ $r == *"closed twice"* ]] && pred PASS step6.killed_twice_says_so "$r" || pred FAIL step6.killed_twice_says_so "$r"
m=$("$A" mark); call recording_transcribe "{\"id\":$full,\"model\":null}" >/dev/null
"$A" wait JobEvent --contains Transcribe --contains '"Done"' --since "$m" --timeout 180 >/dev/null &&
  pred PASS step6.starts_again_when_asked || pred FAIL step6.starts_again_when_asked "$(recording "$full")"

closing_checks
