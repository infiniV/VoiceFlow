# shellcheck shell=bash
# What the parts of scripts/agent-e2e.sh share. It runs every part in a shell of its own, after this file, and gives it
# $PART, $RES (its folder in the results), $SUMMARY, $FAILED, $ROOT, $A (scripts/vf-agent) and $JFK (the clip).
MODEL_ID=cohere-2-nano-q4
SENTENCE="and so my fellow americans ask not what your country can do for you ask what you can do for your country"

say() { echo "$*" | tee -a "$SUMMARY"; }
pred() { # pred <PASS|FAIL> <name> [detail]
  say "$1 $2${3:+ :: $3}"
  [ "$1" = FAIL ] && FAILED=1
  return 0
}
norm() { python3 -I -c 'import re,sys; print(" ".join(re.sub(r"[^a-z0-9 ]+"," ",sys.stdin.read().lower()).split()))'; }
jq_py() { python3 -I -c "import json,sys; d=json.load(sys.stdin); $1" "${@:2}"; }
CALLN=0
call() { # call <command> [json]: prints the reply and keeps a copy in $RES
  CALLN=$((CALLN + 1))
  "$A" call "$@" | tee "$RES/call-$CALLN-$1.json"
}

SETUP_DATA=""
SETUP_NAME=setup
end_setup() { # stops the second instance and keeps its evidence
  [ -n "$SETUP_DATA" ] || return 0
  mkdir -p "$RES/$SETUP_NAME"
  cp -f "$SETUP_DATA"/e2e/{app.log,events.jsonl,delivered.txt} "$RES/$SETUP_NAME/" 2>/dev/null
  local out
  if out=$("$A" stop "$SETUP_DATA" 2>&1); then pred PASS "$SETUP_NAME.teardown" "$out"; else pred FAIL "$SETUP_NAME.teardown" "$out"; fi
  [ "${VF_AGENT_KEEP:-0}" = 1 ] && say "INFO kept data dir $SETUP_DATA" || rm -rf "$SETUP_DATA"
  SETUP_DATA=""
}

finish() {
  [ -n "${LLM_PID:-}" ] && kill "$LLM_PID" 2>/dev/null
  [ -n "${TERM_PID:-}" ] && kill "$TERM_PID" 2>/dev/null
  [ -n "${SLOW_PID:-}" ] && kill "$SLOW_PID" 2>/dev/null
  end_setup
  if [ -n "$VF_AGENT_DATA" ]; then
    cp -f "$VF_AGENT_DATA"/e2e/{app.log,events.jsonl,delivered.txt,instance.json} "$RES/" 2>/dev/null
    local stopped
    stopped=$("$A" stop 2>&1)
    if [ $? = 0 ]; then pred PASS teardown "$stopped"; else pred FAIL teardown "$stopped"; fi
    [ "${VF_AGENT_KEEP:-0}" = 1 ] && say "INFO kept data dir $VF_AGENT_DATA" || rm -rf "$VF_AGENT_DATA"
  fi
  [ "$ENDED" = 1 ] || pred FAIL "$PART.ran" "it stopped before its end"
  echo "-- $PART: ${SECONDS}s"
  exit "$FAILED"
}

# Checks that a script of its own prints, as PASS and FAIL lines: `checks_of <name> <least number> <script>`.
checks_of() {
  local verdict name detail
  while read -r verdict name detail; do
    case $verdict in PASS | FAIL) pred "$verdict" "$name" "${detail#:: }" ;; esac
  done < <("$ROOT/$3" "$RES/$1" 2>"$RES/$1.err")
  [ "$(grep -c " $1\." "$SUMMARY")" -ge "$2" ] || pred FAIL "$1.ran" "$(tail -3 "$RES/$1.err")"
}

open_app() { # an instance of its own for this part, with the speech model on the CPU; `finish` stops it
  local out doc rc new r eng backend
  out=$("$A" start 2>&1)
  VF_AGENT_DATA=$(echo "$out" | sed -n 's/^DATA=//p')
  if [ -n "$VF_AGENT_DATA" ]; then
    pred PASS launch "$(echo "$out" | tail -1)"
  else
    pred FAIL launch "$out"; exit 1
  fi
  SINK=$VF_AGENT_DATA/e2e/delivered.txt
  doc=$("$A" doctor 2>&1)
  rc=$?
  echo "$doc" >"$RES/doctor.txt"
  if [ "$rc" = 0 ]; then
    pred PASS isolation "headless, broadway $(grep -o "display :[0-9]*" "$RES/doctor.txt"), private D-Bus, no WAYLAND_DISPLAY/DISPLAY"
  else
    pred FAIL isolation "$(grep '^FAIL' "$RES/doctor.txt" | head -2)"; exit 1
  fi

  # auto_transcribe stays on (the default): step 4 also presses Transcribe while the auto job is queued or running,
  # and the queue must refuse the duplicate (vf-meetings test enqueue_is_idempotent_per_recording_and_kind_*).
  new=$(call get_settings | jq_py "s=d['ok']; s['stt']['compute']='Cpu'; print(json.dumps({'settings': s}))")
  call set_settings "$new" | grep -q '"ok"' || say "INFO set_settings failed"
  r=$(call select_model "{\"id\":\"$MODEL_ID\"}")
  echo "$r" | grep -q '"ok"' && pred PASS select_model "$MODEL_ID loaded ($(grep -o 'stt model loaded: .*' "$VF_AGENT_DATA/e2e/app.log" | tail -1))" ||
    { pred FAIL select_model "$r"; exit 1; }
  # Settings, Speech model and This computer show this backend ("cpu" here: compute is forced to Cpu above).
  eng=$(call engine_info)
  backend=$(echo "$eng" | jq_py 'o=d.get("ok") or {}; print(o.get("backend","") if o.get("model")=="'"$MODEL_ID"'" else "")' 2>/dev/null)
  [ -n "$backend" ] && pred PASS engine_info "backend=$backend" || pred FAIL engine_info "$eng"
}

dictate() { # dictate <label>: one hold of the JFK clip; prints what reached the sink
  local before m
  before=$(stat -c %s "$SINK" 2>/dev/null || echo 0)
  m=$("$A" mark)
  "$A" ptt start --audio-file "$JFK" >/dev/null || { echo "[ptt start failed]"; return; }
  "$A" wait PhaseEvent --contains Recording --since "$m" --timeout 10 >/dev/null || { echo "[never recorded]"; return; }
  "$A" wait AudioFileEnd --contains Dictation --since "$m" --timeout 30 >/dev/null || { echo "[file never ended]"; return; }
  "$A" ptt stop >/dev/null
  "$A" wait PhaseEvent --contains '"Idle"' --since "$m" --timeout 60 >/dev/null || { echo "[never idle]"; return; }
  tail -c +$((before + 1)) "$SINK" 2>/dev/null
}

# What the pill showed, in order: `pill_says <name> <mark> "Recording Writing Sent"`. Waits up to 5 s for the last one.
pill_says() {
  local got
  got=$(python3 -I -c '
import json, sys, time
path, mark, want = sys.argv[1], int(sys.argv[2]), sys.argv[3]
def name(p):
    if isinstance(p, str): return p
    (k, v), = p.items()
    if k == "Copied": return f"Copied:{v["press"]}" + (":failed" if v["failed"] else "")
    if k == "Rest": return f"Rest:{v["press"]}"
    if k == "NoText": return ("NoWords:" if v["voice"] else "NoText:") + ("kept" if v["kept"] else "lost")
    if k == "Kept": return "Kept:" + v["why"]
    return k
end = time.time() + 5
while True:
    seen = []
    for line in open(path).read().split("\n")[mark:-1]:
        e = json.loads(line)
        if e["event"] == "PillEvent" and (n := name(e["payload"]["pill"])) not in seen[-1:]: seen.append(n)
    got = " ".join(seen)
    if got == want or time.time() > end: break
    time.sleep(0.1)
print(got)' "$VF_AGENT_DATA/e2e/events.jsonl" "$2" "$3")
  [ "$got" = "$3" ] && pred PASS "$1" "$got" || pred FAIL "$1" "want $3, got $got"
}

mkdir -p "$RES/clips"
CLIP=$RES/clips/clip.wav
python3 -I -c "
import sys,wave; r=wave.open(sys.argv[1]); w=wave.open(sys.argv[2],'wb'); w.setparams(r.getparams())
w.writeframes(r.readframes(int(r.getframerate()*3.3))); w.close()" "$JFK" "$CLIP"
SILENCE=$RES/clips/silence.wav
python3 -I -c "
import wave,sys; w=wave.open(sys.argv[1],'wb'); w.setnchannels(1); w.setsampwidth(2); w.setframerate(16000)
w.writeframes(b'\0\0'*16000); w.close()" "$SILENCE"
# So quiet that the voice gate hears nobody: the words must arrive all the same.
QUIET=$RES/clips/quiet.wav
python3 -I -c "
import array,sys,wave
r=wave.open(sys.argv[1]); p=array.array('h', r.readframes(r.getnframes())); w=wave.open(sys.argv[2],'wb'); w.setparams(r.getparams())
w.writeframes(array.array('h', (round(x/600) for x in p)).tobytes()); w.close()" "$CLIP" "$QUIET"

key() { "$A" call hotkey "{\"action\":\"hold\",\"down\":$1${2:+,$2}}" >/dev/null; }
hotkey_take() { # hotkey_take <name> <first press s, or hold> <last press s> [first release heard] [last heard] [want]
  local before m got ms copied want=${6:-pasted}
  before=$(stat -c %s "$SINK" 2>/dev/null || echo 0)
  m=$("$A" mark)
  key true "\"audio\":\"$CLIP\""
  [ "$2" = hold ] || { sleep "$2"; key false "\"heard\":${4:-true}"; }
  "$A" wait AudioFileEnd --contains Dictation --since "$m" --timeout 20 >/dev/null || { pred FAIL "$1" "clip never ended"; return; }
  if [ "$2" = hold ]; then key false; else key true; sleep "$3"; key false "\"heard\":${5:-true}"; fi
  "$A" wait PhaseEvent --contains '"Idle"' --since "$m" --timeout 30 >/dev/null || { pred FAIL "$1" "never idle"; return; }
  got=$(tail -c +$((before + 1)) "$SINK" | tr '\033' '^')
  ms=$(call history_list '{"query":{"search":null,"offset":0,"limit":0}}' | jq_py 'x=max(d["ok"]["items"],key=lambda x:x["id"]); print("t_tail_ms=%s t_paste_ms=%s delivery=%s" % (x["t_tail_ms"],x["t_paste_ms"],json.dumps(x["delivery"])))')
  [[ $ms == *NotPasted* ]] && copied=copied || copied=pasted
  [ "$copied" = "$want" ] || { pred FAIL "$1" "want $want, got \"$got\" $ms"; return; }
  [ "$want" = copied ] && { [ -z "$got" ] && pred PASS "$1" "$ms" || pred FAIL "$1" "copied and pasted: \"$got\""; return; }
  case $got in
    *^*) pred FAIL "$1" "pasted while the key was down: \"$got\"" ;;
    *"fellow Ameri"[ck]ans*) pred PASS "$1" "\"$got\" $ms" ;;
    *) pred FAIL "$1" "got \"$got\" $ms" ;;
  esac
}
# Nothing is lost: whatever happens to a take, history has it, with its audio.
newest() { call history_list '{"query":{"search":null,"offset":0,"limit":0}}' | jq_py 'print(json.dumps(max(d["ok"]["items"],key=lambda x:x["id"])))'; }
field() { python3 -I -c 'import json,sys; v=json.loads(sys.argv[1]).get(sys.argv[2]); print(v if isinstance(v,str) else json.dumps(v))' "$1" "$2"; }
wav_ms() { python3 -I -c "import wave,sys; w=wave.open(sys.argv[1]); print(w.getnframes()*1000//w.getframerate())" "$1" 2>/dev/null || echo 0; }
saved_ms() { wav_ms "$(call history_audio "{\"id\":$(field "$1" id)}" | jq_py 'print(d.get("ok") or "")')"; }
sink_size() { stat -c %s "$SINK" 2>/dev/null || echo 0; }
set_history() { call set_settings "$(call get_settings | jq_py "s=d['ok']; s['history'].update($1); print(json.dumps({'settings': s}))")" >/dev/null; }
take() { # take <wav> <stop|cancel>: one whole take, then its row
  local m; m=$("$A" mark)
  "$A" ptt start --audio-file "$1" >/dev/null
  "$A" wait AudioFileEnd --contains Dictation --since "$m" --timeout 30 >/dev/null
  # A new mark: the take before this one can announce its end after this one started ("no microphone" does).
  m=$("$A" mark)
  "$A" ptt "$2" >/dev/null
  "$A" wait TakeEvent --since "$m" --timeout 60 >/dev/null || { echo '{}'; return; }
  newest
}
row_is() { # row_is <name> <row> <outcome part> <least audio ms, or 0 for no audio> <sink size before>
  local ms; ms=$(saved_ms "$2")
  local got="outcome=$(field "$2" outcome) saved_ms=$ms text=\"$(field "$2" pasted)\""
  if [[ $(field "$2" outcome) != *$3* ]]; then pred FAIL "$1" "want $3, got $got"
  elif [ "$4" = 0 ] && [ "$ms" != 0 ]; then pred FAIL "$1" "audio was kept: $got"
  elif [ "$ms" -lt "$4" ]; then pred FAIL "$1" "want $4 ms of audio, got $got"
  elif [ -n "${5:-}" ] && [ "$(sink_size)" != "$5" ]; then pred FAIL "$1" "something was pasted: $got"
  else pred PASS "$1" "$got"; fi
}
retry() { # retry <name> <row>: history_retranscribe gives the text and the row keeps it
  local r after
  r=$(call history_retranscribe "{\"id\":$(field "$2" id),\"model\":null}")
  after=$(newest)
  [[ $r == *'"ok"'*"fellow Ameri"[ck]ans* && $(field "$after" pasted) == *"fellow Ameri"[ck]ans* && $(field "$after" outcome) == *Retry* ]] &&
    pred PASS "$1" "outcome=$(field "$after" outcome)" || pred FAIL "$1" "$r row=$after"
}

desktop() { call desktop "$1" | jq_py "d=d['ok']; $2"; }
clip_has() { desktop '{}' "sys.stdout.write(d['clipboard'] or '')"; }
# deliver_is <name> <row> <python on x, the delivery> <what the windows got> <what the clipboard must have>
deliver_is() {
  local d clip; d=$(field "$2" delivery); clip=$(clip_has)
  if ! python3 -I -c 'import json,sys; x=json.loads(sys.argv[1]); sys.exit(not eval(sys.argv[2]))' "$d" "$3"; then pred FAIL "$1" "want $3, got $d"
  elif [ -n "$4" ]; then pred FAIL "$1" "$4"
  elif [ "$clip" != "$5" ]; then pred FAIL "$1" "clipboard has \"$clip\", want \"$5\""
  else pred PASS "$1" "$d"; fi
}
mic_is() { call mic_state | jq_py "o=d['ok']; p=o['proofs']['devices'].get('fake', {}); print($1)"; }
app_pid() { sed -n 's/^app=//p' "$VF_AGENT_DATA/e2e/pids"; }
now_ms() { date +%s%3N; }
recording() { call recording_get "{\"id\":$1}" | jq_py 'print(json.dumps(d.get("ok",{}).get("recording",{})))'; }
start_meeting() { call meeting_start "{\"mic\":\"file:$SILENCE\",\"loopback\":\"file:$JFK\"}" | jq_py 'print(d.get("ok",""))'; }
writing() { "$A" wait JobEvent --contains Transcribe --contains Running --contains "\"id\":$full," --since "$m" --timeout 90 >/dev/null; }

# Last in every part that dictated: nothing is lost, and no log has the words.
closing_checks() {
  local running leaks
  running=$(call history_list '{"query":{"search":null,"offset":0,"limit":0}}' | jq_py 'print(sum(x.get("outcome") is None for x in d["ok"]["items"]))')
  [ "$running" = 0 ] && pred PASS takes.every_row_has_an_outcome || pred FAIL takes.every_row_has_an_outcome "$running rows without one"

  leaks=$(grep -rniE "fellow|ameri[ck]ans|settings ?fields|orrery" "$VF_AGENT_DATA/logs" "$VF_AGENT_DATA/e2e/app.log" | cut -c1-200 | head -3)
  [ -s "$VF_AGENT_DATA/logs/voiceflow.log" ] && [ -z "$leaks" ] && pred PASS logs.no_dictated_text || pred FAIL logs.no_dictated_text "${leaks:-no log file}"

  grep -E "ERROR|panicked" "$VF_AGENT_DATA/e2e/app.log" | head -5 | sed 's/^/INFO app.log: /' | tee -a "$SUMMARY"
}
