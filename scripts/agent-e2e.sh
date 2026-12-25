#!/usr/bin/env bash
# Headless end-to-end loop for agents (no window, tray, focus change, keystroke, clipboard or sound): dictate the JFK
# clip into the file sink, correct it and accept the suggested spelling, dictate again, drive the hotkey (tap, hold, slow
# press), lose takes in every way (noise, cancel, missed speech, a kill) and find them in history, record a file-backed meeting (mic = silence,
# loopback = JFK) and transcribe it, delete its folder and fill its disk while it records, and kill the app twice in the
# middle of a transcript. Then dictate beside a long transcript, and with the speech worker killed, stopped and
# unloaded. Before all that, scripts/e2e-data.sh starts the app on damaged data folders and scripts/e2e-privacy.sh
# checks staying offline, the problem report and "Erase everything", and scripts/e2e-updates.sh updates an AppImage.
# Then a second instance where setup is not done and the speech model comes late, and one for each way GNOME and KDE
# can paste, or not. Last, scripts/ci/check-isolation.sh runs a dev build beside a release build, unless the build is skipped.
#
# Env: VF_AGENT_SKIP_BUILD=1 reuse the binary; VF_AGENT_KEEP=1 keep the data dir; VF_AGENT_RESULTS results root
# (default /tmp/vf-agent-results); plus scripts/vf-agent's (CARGO_TARGET_DIR, VF_AGENT_PROFILE, models).
# Prints PASS/FAIL lines, writes $RES/summary.txt, stops only the PIDs it started, exits 0 only when all pass.
set -uo pipefail
# A file that hits its size limit is then a write error, as on a full disk, and does not kill the app (step5).
trap '' XFSZ
ROOT=$(cd "$(dirname "$0")/.." && pwd)
A=$ROOT/scripts/vf-agent
JFK=${VF_AGENT_JFK:-$HOME/.cache/voiceflow-test-models/jfk.wav}
MODEL_ID=cohere-2-nano-q4
SENTENCE="and so my fellow americans ask not what your country can do for you ask what you can do for your country"

RUN_ID=$(date +%Y%m%d-%H%M%S)-$$
RES=${VF_AGENT_RESULTS:-/tmp/vf-agent-results}/$RUN_ID
mkdir -p "$RES"
SUMMARY=$RES/summary.txt
: >"$SUMMARY"
FAILED=0
export VF_AGENT_DATA=""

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
  [ "$FAILED" = 0 ] && say "AGENT E2E PASS" || say "AGENT E2E FAIL"
  say "results: $SUMMARY"
  exit "$FAILED"
}
trap finish EXIT

if [ "${VF_AGENT_SKIP_BUILD:-0}" != 1 ]; then
  "$A" build >"$RES/build.log" 2>&1 || { pred FAIL build "see $RES/build.log"; exit 1; }
fi
[ -f "$JFK" ] || { pred FAIL preflight "no JFK clip at $JFK"; exit 1; }

# Damaged settings, databases and folders, a failed migration and the v1 import, each on its own folder.
while read -r verdict name detail; do
  case $verdict in PASS | FAIL) pred "$verdict" "$name" "${detail#:: }" ;; esac
done < <("$ROOT/scripts/e2e-data.sh" "$RES/data" 2>"$RES/data.err")
[ "$(grep -c ' data\.' "$SUMMARY")" -ge 25 ] || pred FAIL data.ran "$(tail -3 "$RES/data.err")"

# What leaves the machine, the problem report and "Erase everything", on folders of their own.
while read -r verdict name detail; do
  case $verdict in PASS | FAIL) pred "$verdict" "$name" "${detail#:: }" ;; esac
done < <("$ROOT/scripts/e2e-privacy.sh" "$RES/privacy" 2>"$RES/privacy.err")
[ "$(grep -c ' privacy\.' "$SUMMARY")" -ge 35 ] || pred FAIL privacy.ran "$(tail -3 "$RES/privacy.err")"

# Updates against a server on this computer: who gets one, what is refused, and a real AppImage that replaces itself.
while read -r verdict name detail; do
  case $verdict in PASS | FAIL) pred "$verdict" "$name" "${detail#:: }" ;; esac
done < <("$ROOT/scripts/e2e-updates.sh" "$RES/updates" 2>"$RES/updates.err")
[ "$(grep -c ' updates\.' "$SUMMARY")" -ge 43 ] || pred FAIL updates.ran "$(tail -3 "$RES/updates.err")"

# The app finds this git first. It is the real one, and hangs while the file `slow` is there.
mkdir -p "$RES/bin"
cat >"$RES/bin/git" <<EOF
#!/bin/sh
[ -e "$RES/bin/slow" ] && { touch "$RES/bin/hung"; exec sleep 5; }
exec "$(command -v git)" "\$@"
EOF
chmod +x "$RES/bin/git"
out=$(PATH="$RES/bin:$PATH" "$A" start 2>&1)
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

pm=$("$A" mark); text1=$(dictate first)
pill_says pill.sent_then_gone "$pm" "Recording Writing Sent Hidden"
printf '%s' "$text1" >"$RES/delivered1.txt"
[ "$(printf '%s' "$text1" | norm)" = "$SENTENCE" ] && pred PASS step2.jfk_delivered "\"$text1\"" || pred FAIL step2.jfk_delivered "got \"$text1\""
hist=$(call history_list '{"query":{"search":null,"offset":0,"limit":0}}')
row=$(echo "$hist" | jq_py '
it=[x for x in d.get("ok",{}).get("items",[]) if x.get("stt_model")=="'$MODEL_ID'"]
x=it[0] if it else {}
keys=["audio_ms","t_stt_ms","t_tail_ms","t_rules_ms","t_llm_ms","t_paste_ms"]
ok=len(it)==1 and isinstance(x.get("t_tail_ms"),int) and isinstance(x.get("t_paste_ms"),int) and (x.get("audio_ms") or 0)>0 and x.get("delivery")=={"Pasted":{"method":"FileSink"}}
print("OK" if ok else "BAD", len(it), " ".join(f"{k}={x.get(k)}" for k in keys), "release_to_paste_ms=%s" % ((x.get("t_tail_ms") or 0)+(x.get("t_rules_ms") or 0)+(x.get("t_paste_ms") or 0)), "delivery=%s" % json.dumps(x.get("delivery")))')
[ "${row%% *}" = OK ] && pred PASS step2.dictation_row "${row#* }" || pred FAIL step2.dictation_row "${row#* }"

# The pill shows words while somebody talks: soon, all along the take, and none once the key is up. The text of the take
# is the same without them, byte for byte. A computer that is too slow shows none, and its log says so.
words() { # words <mark>: "ok|bad <what the take with that mark showed>"
  python3 -I -c '
import json, sys
lines = [json.loads(l) for l in open(sys.argv[1]).read().split("\n")[int(sys.argv[2]):-1]]
at = lambda name, has="": next((e["t_ms"] for e in lines if e["event"] == name and has in json.dumps(e["payload"])), None)
began, ended = at("PhaseEvent", "Recording"), at("PhaseEvent", "Transcribing")
words = [(e["t_ms"], e["payload"]["text"]) for e in lines if e["event"] == "WordsEvent"]
if not words or None in (began, ended): sys.exit(print("none"))
times = [t for t, _ in words]
gap = max(b - a for a, b in zip(times, times[1:] + [ended]))
ok = times[0] - began <= 3500 and len(words) >= 5 and gap <= 4000 and times[-1] <= ended
print("ok" if ok else "bad", f"first after {times[0] - began} ms, {len(words)} times, longest wait {gap} ms:", "".join(t for _, t in words))' "$VF_AGENT_DATA/e2e/events.jsonl" "$1"
}
got=$(words "$pm"); looks=$(grep -h "looks for the pill" "$VF_AGENT_DATA"/logs/*.log | tail -1 | grep -o "[0-9]* looks.*")
if [[ $got = ok* && $got = *"country can do for you"* ]]; then pred PASS words.while_talking "$got ($looks)"
elif [[ $looks = *"too slow"* ]]; then say "INFO words.while_talking not checked, this computer is too slow for it: $looks"
else pred FAIL words.while_talking "$got ($looks)"; fi
live_words() { call set_settings "$(call get_settings | jq_py "s=d['ok']; s['ui']['live_words']=$1; print(json.dumps({'settings': s}))")" >/dev/null; }
live_words False
m=$("$A" mark); got=$(dictate without_words)
[ "$got" = "$text1" ] && [ "$(words "$m")" = none ] && pred PASS words.change_nothing "the same ${#got} characters without them" ||
  pred FAIL words.change_nothing "without: \"$got\", with: \"$text1\"; shown: $(words "$m")"
live_words True

edit_row() { # edit_row <said> <fixed>
  local e
  e=$(echo "$hist" | jq_py '
x=[x for x in d["ok"]["items"] if x["stt_model"]=="'$MODEL_ID'"][0]; print(json.dumps({"id": x["id"], "fin": x["pasted"].replace(sys.argv[1],sys.argv[2])}))' "$1" "$2" 2>/dev/null)
  call history_edit "${e:-{\}}"
}
# One everyday word is never the start of a rule, whatever it was changed to.
everyday=$(edit_row "Americans" "Amerikans")
[ "$(echo "$everyday" | jq_py 'print(d.get("ok"))')" = "[]" ] && pred PASS step3.everyday_word_not_suggested ||
  pred FAIL step3.everyday_word_not_suggested "$everyday"
# A correction only suggests: no rule may be active until the suggestion gets a yes.
asked=$(edit_row "fellow Americans" "phellow Amerikans")
active=$(call learning_metrics | jq_py 'print(d["ok"]["active_rules"], d["ok"]["candidates"])')
sid=$(echo "$asked" | jq_py 'print(*[s["id"] for s in d.get("ok",[]) if (s["heard"], s["term"]) == ("fellow Americans", "phellow Amerikans")])')
[ -n "$sid" ] && [ "$active" = "0 1" ] && pred PASS step3.edit_only_suggests "active and waiting rules: $active" ||
  pred FAIL step3.edit_only_suggests "active and waiting rules: $active; $asked"
learned=$(call suggestion_answer "{\"id\":${sid:-0},\"yes\":true}")
echo "$learned" | jq_py 'e=d["ok"]; sys.exit((e["heard_as"], e["term"], e["status"]) != (["fellow Americans"], "phellow Amerikans", "Active"))' &&
  pred PASS step3.suggestion_accepted "fellow Americans -> phellow Amerikans" || pred FAIL step3.suggestion_accepted "$learned"
text2=$(dictate second)
printf '%s' "$text2" >"$RES/delivered2.txt"
printf '%s' "$text2" | grep -q "phellow Amerikans" && pred PASS step3.second_delivery_learned "\"$text2\"" || pred FAIL step3.second_delivery_learned "got \"$text2\""
# Gone again, so every later take must bring back the words as they were said.
call dictionary_delete "{\"id\":$(echo "$learned" | jq_py 'print(d["ok"]["id"])')}" >/dev/null

# A snippet from an older version is said by its name.
snip=$(call dictionary_upsert '{"entry":{"id":0,"term":"fellow","heard_as":[],"kind":"Snippet","expansion":"dear old","apps":[],"source":"Manual","status":"Active","stt_bias":false,"case_sensitive":false,"hits":0,"misses":0,"created_at":"2026-12-01T00:00:00Z","last_used_at":null}}')
text3=$(dictate snippet)
printf '%s' "$text3" | grep -q "dear old Americans" && pred PASS step3.old_snippet_expands "\"$text3\"" || pred FAIL step3.old_snippet_expands "got \"$text3\" $snip"
call dictionary_delete "{\"id\":$(echo "$snip" | jq_py 'print(d.get("ok",{}).get("id",0))')}" >/dev/null

# The hotkey path: `hotkey` moves a fake key through the real watchdog, tracker, reducer and paste wait. The sink writes
# an escape code if the paste is sent while a key is down.
CLIP=$VF_AGENT_DATA/clip.wav
python3 -I -c "
import sys,wave; r=wave.open(sys.argv[1]); w=wave.open(sys.argv[2],'wb'); w.setparams(r.getparams())
w.writeframes(r.readframes(int(r.getframerate()*3.3))); w.close()" "$JFK" "$CLIP"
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
hotkey_take hotkey.tap_tap 0.1 0.1
hotkey_take hotkey.hold hold 0
hotkey_take hotkey.slow_second_press 0.1 0.4
# A desktop that has reported releases and then misses one: the key may still be down, so the text is only copied.
pm=$("$A" mark); hotkey_take hotkey.one_release_lost 0.1 0.4 true false copied
pill_says pill.not_pasted "$pm" "Recording Writing Copied:CtrlV:failed"
# Binds that never report a release: known after the first missing one, so the paste stops waiting for it.
hotkey_take hotkey.no_releases 0.1 0.4 false false

# AI cleanup against a local fake provider: it works, and neither its reply, its error nor the take reaches a log.
python3 -I -c "
import http.server, json, re, sys
class H(http.server.BaseHTTPRequestHandler):
    def do_POST(self):
        said = json.loads(self.rfile.read(int(self.headers['content-length'])))['messages'][-1]['content']
        said = re.sub('</?transcript>', '', said).strip()
        bad = self.path.startswith('/bad')
        body = {'error': {'message': 'cannot process: ' + said}} if bad else {'choices': [{'message': {'content': said + '!'}, 'finish_reason': 'stop'}]}
        body = json.dumps(body).encode()
        self.send_response(400 if bad else 200); self.send_header('content-length', str(len(body))); self.end_headers(); self.wfile.write(body)
    def log_message(self, *a): pass
s = http.server.HTTPServer(('127.0.0.1', 0), H); print(s.server_port, flush=True); s.serve_forever()" >"$RES/llm-port" 2>"$RES/llm.log" &
LLM_PID=$!
for _ in $(seq 50); do [ -s "$RES/llm-port" ] && break; sleep 0.1; done
PORT=$(cat "$RES/llm-port")
use_provider() { # use_provider <good|bad>
  call provider_upsert "{\"provider\":{\"id\":\"fake-$1\",\"kind\":\"OpenAiCompatible\",\"name\":\"Fake\",\"base_url\":\"http://127.0.0.1:$PORT/$1\",\"default_model\":\"m\"},\"api_key\":null}" >/dev/null
  call set_settings "$(call get_settings | jq_py "s=d['ok']; s['text']['cleanup'].update(enabled=True, provider='fake-$1'); print(json.dumps({'settings': s}))")" >/dev/null
}
use_provider good; hotkey_take cleanup.applied hold 0
[ "$(tail -c 1 "$SINK")" = "!" ] && pred PASS cleanup.reply_used || pred FAIL cleanup.reply_used "$(tail -c 60 "$SINK")"
use_provider bad; hotkey_take cleanup.failed_still_pastes hold 0
kill "$LLM_PID"
call set_settings "$(call get_settings | jq_py "s=d['ok']; s['text']['cleanup']['enabled']=False; print(json.dumps({'settings': s}))")" >/dev/null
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

# Delivery tells the truth. The desktop is in memory (vf-output's desk.rs) and the pipeline is the real one.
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
desktop '{"focus":{"id":"main","app":"foot"},"copy":"from another app"}' '' >/dev/null
pm=$("$A" mark); n=$(sink_size); r=$(take "$CLIP" stop)
[ "$(tail -c +$((n + 1)) "$SINK")" = "$(field "$r" pasted)" ] && bad= || bad="the window did not get the text"
deliver_is delivery.landed_and_the_clipboard_is_back "$r" 'x == {"Pasted": {"method": "FileSink"}}' "$bad" "from another app"
pill_says pill.landed "$pm" "Recording Writing Sent Hidden"

desktop '{"late_ms":60000}' '' >/dev/null
pm=$("$A" mark); n=$(sink_size); r=$(take "$CLIP" stop)
[ "$(sink_size)" = "$n" ] && bad= || bad="a window that hangs got text"
deliver_is delivery.not_landed_keeps_the_text "$r" 'x["NotPasted"]["rest"] is False' "$bad" "$(field "$r" pasted)"
pill_says pill.names_the_terminals_key "$pm" "Recording Writing Copied:CtrlShiftV:failed"
desktop '{"late_ms":0}' '' >/dev/null

# The second press ends the take and stays down, so the text waits while the window changes.
n=$(sink_size); m=$("$A" mark)
key true "\"audio\":\"$CLIP\""; sleep 0.1; key false
"$A" wait AudioFileEnd --contains Dictation --since "$m" --timeout 20 >/dev/null
key true; desktop '{"focus":{"id":"b","app":"firefox"}}' '' >/dev/null; sleep 0.1; key false
"$A" wait TakeEvent --since "$m" --timeout 60 >/dev/null
r=$(newest)
[ "$(sink_size)" = "$n" ] && [ ! -e "${SINK%.txt}.b.txt" ] && bad= || bad="a window got text"
deliver_is delivery.changed_window_gets_nothing "$r" '"another window" in x["NotPasted"]["reason"]' "$bad" "$(field "$r" pasted)"
pill_says pill.names_the_key_of_the_window_in_front "$m" "Recording Writing Copied:CtrlV:failed"

# Over 700 characters into a terminal: whole, in parts; then the focus moves after the first one. The clip is too short
# for that, so the newest row gets a long final text and paste_last delivers it, with the same pipeline as a take.
LONG=$(python3 -I -c "print(''.join('Teil %d: caf\u00e9, na\u00efve, \U0001F469\u200D\U0001F4BB fertig. ' % i for i in range(60)).strip())")
got=$(call history_edit "$(python3 -I -c 'import json,sys; print(json.dumps({"id": json.loads(sys.argv[1])["id"], "fin": sys.argv[2]}))' "$r" "$LONG")")
[[ $got == *'"ok"'* && $got != *'"from"'* ]] || pred FAIL delivery.long_text_is_ready "$got"
desktop '{"focus":{"id":"main","app":"foot"},"copy":"from another app"}' '' >/dev/null
sizes() { desktop '{}' "print(*[n for _, n in d['pastes'][$1:]])"; }
before=$(desktop '{}' "print(len(d['pastes']))"); n=$(sink_size); call paste_last >/dev/null
parts=$(sizes "$before")
if [ "$(tail -c +$((n + 1)) "$SINK")" != "$LONG" ]; then pred FAIL delivery.long_text_in_parts "the terminal did not get the text byte for byte, parts: $parts"
elif ! python3 -I -c 'import sys; p=[int(x) for x in sys.argv[1:]]; sys.exit(not (len(p) > 2 and max(p) <= 700))' $parts; then pred FAIL delivery.long_text_in_parts "parts: $parts"
elif [ "$(clip_has)" != "from another app" ]; then pred FAIL delivery.long_text_in_parts "the clipboard is not back"
else pred PASS delivery.long_text_in_parts "parts: $parts"; fi

pm=$("$A" mark); n=$(sink_size); desktop '{"move_after":1}' '' >/dev/null; call paste_last >/dev/null
first=$(tail -c +$((n + 1)) "$SINK"; printf x); first=${first%x}; rest=$(clip_has; printf x); rest=${rest%x}
if [ -n "$first" ] && [ -n "$rest" ] && [ "$first$rest" = "$LONG" ] && [ ! -e "${SINK%.txt}.other.txt" ]; then
  pred PASS delivery.long_text_stops_when_the_window_changes "${#first} characters pasted, ${#rest} on the clipboard"
else pred FAIL delivery.long_text_stops_when_the_window_changes "${#first} characters pasted, ${#rest} on the clipboard, ${#LONG} in all"; fi
pill_says pill.names_the_key_for_the_rest "$pm" "Rest:CtrlShiftV"
# File names: a terminal whose shell is in a project gets the name as the project spells it. No clip here says a file
# name, so `hear` stands in for the speech model's words; the terminal, its process and git are real.
PROJECT=$VF_AGENT_DATA/orrery
mkdir -p "$PROJECT/web/src" "$PROJECT/dist"
touch "$PROJECT"/web/src/{settingsFields.ts,main.tsx} "$PROJECT/dist/settingsFields.js"
echo dist/ >"$PROJECT/.gitignore"
GIT_CONFIG_GLOBAL=/dev/null git -C "$PROJECT" init -q
OPEN_TERMINAL='
import os, pty, sys
pid, fd = pty.fork()
if pid == 0:
    os.chdir(sys.argv[1]); os.execvp("sleep", ["sleep", "600"])
os.waitpid(pid, 0)'
python3 -I -c "$OPEN_TERMINAL" "$PROJECT/web/src" >/dev/null 2>&1 &
TERM_PID=$!
SAID="Look at settings fields dot ts, then open the main page."
file_names() { # file_names <name> <switch> <app> <want>
  call set_settings "$(call get_settings | jq_py "s=d['ok']; s['text']['file_names']=$2; print(json.dumps({'settings': s}))")" >/dev/null
  desktop "{\"focus\":{\"id\":\"main\",\"app\":\"$3\",\"pid\":$TERM_PID}}" '' >/dev/null
  call hear "{\"text\":\"$SAID\"}" >/dev/null
  local n r got; n=$(sink_size); r=$(take "$CLIP" stop); got=$(tail -c +$((n + 1)) "$SINK")
  [ "$got" = "$4" ] && [ "$(field "$r" pasted)" = "$4" ] && pred PASS "$1" "\"$got\"" || pred FAIL "$1" "want \"$4\", got \"$got\", history \"$(field "$r" pasted)\""
}
file_names names.written_as_the_project_spells_them True foot "Look at settingsFields.ts, then open the main page."
file_names names.switch_off False foot "$SAID"
file_names names.not_outside_a_terminal True firefox "$SAID"

# A project no take has seen, whose listing hangs, and the user only clicks into it at the end: the text goes out as
# said, and as soon as with the switch off.
SLOW=$VF_AGENT_DATA/orrery-slow
mkdir -p "$SLOW" && touch "$SLOW/settingsFields.ts" && GIT_CONFIG_GLOBAL=/dev/null git -C "$SLOW" init -q
python3 -I -c "$OPEN_TERMINAL" "$SLOW" >/dev/null 2>&1 &
SLOW_PID=$!
# Without the time in the speech model, which moves by a second or more when the machine is busy.
late_click() { # late_click <switch>: prints the ms from the release to the end of the take, outside the speech model
  call set_settings "$(call get_settings | jq_py "s=d['ok']; s['text']['file_names']=$1; print(json.dumps({'settings': s}))")" >/dev/null
  desktop '{"focus":{"id":"main","app":"firefox"}}' '' >/dev/null
  call hear "{\"text\":\"$SAID\"}" >/dev/null
  local m t ms; m=$("$A" mark)
  "$A" ptt start --audio-file "$CLIP" >/dev/null
  "$A" wait AudioFileEnd --contains Dictation --since "$m" --timeout 30 >/dev/null
  desktop "{\"focus\":{\"id\":\"main\",\"app\":\"foot\",\"pid\":$SLOW_PID}}" '' >/dev/null
  m=$("$A" mark); t=$(date +%s%3N)
  "$A" ptt stop >/dev/null
  "$A" wait TakeEvent --since "$m" --timeout 60 >/dev/null
  ms=$(($(date +%s%3N) - t)); echo $((ms - $(field "$(newest)" t_stt_ms)))
}
off_ms=$(late_click False)
touch "$RES/bin/slow"; n=$(sink_size); slow_ms=$(late_click True); got=$(tail -c +$((n + 1)) "$SINK"); rm -f "$RES/bin/slow"
detail="$slow_ms ms from release to the end outside the speech model, $off_ms with the switch off, git hangs 5000: \"$got\""
[ -e "$RES/bin/hung" ] && [ "$got" = "$SAID" ] && [ $((slow_ms - off_ms)) -lt 500 ] && pred PASS names.a_slow_listing_delays_nothing "$detail" || pred FAIL names.a_slow_listing_delays_nothing "$detail"
kill "$TERM_PID" "$SLOW_PID"; TERM_PID= SLOW_PID=
call set_settings "$(call get_settings | jq_py "s=d['ok']; s['text']['file_names']=True; print(json.dumps({'settings': s}))")" >/dev/null
desktop '{"focus":{"id":"main","app":null}}' '' >/dev/null

NOISE=$VF_AGENT_DATA/noise.wav
python3 -I -c "
import array,random,sys,wave
random.seed(7); w=wave.open(sys.argv[1],'wb'); w.setnchannels(1); w.setsampwidth(2); w.setframerate(16000)
w.writeframes(array.array('h', (random.randint(-500,500) for _ in range(16000*9))).tobytes()); w.close()" "$NOISE"
pm=$("$A" mark); n=$(sink_size); row_is takes.noise_leaves_a_row_with_audio "$(take "$NOISE" stop)" '"Empty"' 9000 "$n"
pill_says pill.nothing_heard "$pm" "Recording Writing NothingHeard"

SILENCE=$VF_AGENT_DATA/silence.wav
python3 -I -c "
import wave,sys; w=wave.open(sys.argv[1],'wb'); w.setnchannels(1); w.setsampwidth(2); w.setframerate(16000)
w.writeframes(b'\0\0'*16000); w.close()" "$SILENCE"
pm=$("$A" mark); row_is takes.dead_microphone "$(take "$SILENCE" stop)" DeadMic 1000 "$n"
pill_says pill.silent_microphone "$pm" "Recording Writing Silent"
# On half a second of nothing the model alone writes "Okay." or "Yeah.".
TAP=$VF_AGENT_DATA/tap.wav
python3 -I -c "
import wave,sys; w=wave.open(sys.argv[1],'wb'); w.setnchannels(1); w.setsampwidth(2); w.setframerate(16000)
w.writeframes(b'\0\0'*8000); w.close()" "$TAP"
row_is takes.empty_tap_pastes_nothing "$(take "$TAP" stop)" DeadMic 500 "$n"

# So quiet that the voice gate hears nobody: the words must arrive all the same.
QUIET=$VF_AGENT_DATA/quiet.wav
python3 -I -c "
import array,sys,wave
r=wave.open(sys.argv[1]); p=array.array('h', r.readframes(r.getnframes())); w=wave.open(sys.argv[2],'wb'); w.setparams(r.getparams())
w.writeframes(array.array('h', (round(x/600) for x in p)).tobytes()); w.close()" "$CLIP" "$QUIET"
quiet=$(take "$QUIET" stop)
row_is takes.quiet_take_is_delivered "$quiet" Delivered 3300
[[ $(field "$quiet" pasted) == *"fellow Ameri"[ck]ans* ]] && pred PASS takes.quiet_take_has_its_words "$(field "$quiet" pasted)" ||
  pred FAIL takes.quiet_take_has_its_words "$(field "$quiet" pasted)"

sleep 1 # the card of the take before is gone, else the key press takes it away first
pm=$("$A" mark); "$A" ptt start >/dev/null
pill_says pill.no_microphone "$pm" "NoMic"

# The microphone path without a device: quiet for 3 s, then the clip.
MIC=$VF_AGENT_DATA/mic.wav
python3 -I -c "
import sys,wave
with wave.open(sys.argv[1]) as r: p, pcm = r.getparams(), r.readframes(r.getnframes())
with wave.open(sys.argv[2],'wb') as w: w.setparams(p); w.writeframes(b'\\0' * (p.framerate * 3 * p.sampwidth * p.nchannels) + pcm)" "$CLIP" "$MIC"
mic_is() { call mic_state | jq_py "o=d['ok']; p=o['proofs']['devices'].get('fake', {}); print($1)"; }
call fake_mic "{\"path\":\"$MIC\",\"delay_ms\":60}" >/dev/null
for _ in $(seq 50); do [ "$(mic_is 'o["open"]')" = True ] && break; sleep 0.1; done
sleep 1; m=$("$A" mark); "$A" ptt start >/dev/null; sleep 6.5; "$A" ptt stop >/dev/null
"$A" wait TakeEvent --since "$m" --timeout 60 >/dev/null; heard=$(newest)
[[ $(field "$heard" pasted) == *"fellow Ameri"[ck]ans* ]] && row_is mic.take_is_delivered "$heard" Delivered 6500 || pred FAIL mic.take_is_delivered "$heard"
proof=$(mic_is 'p.get("clean"), p.get("opened_in")')
[[ $proof == "1 "* ]] && pred PASS mic.clean_take_is_counted "$proof" || pred FAIL mic.clean_take_is_counted "$proof"

# The start sound waits until it cannot pass for a first word: about 230 ms here. The take and the pill do not wait for it,
# and a take that ends before that has none.
call fake_mic "{\"path\":\"$MIC\",\"delay_ms\":180}" >/dev/null
for _ in $(seq 50); do [ "$(mic_is 'o["open"]')" = True ] && break; sleep 0.1; done
sleep 1; m=$("$A" mark); "$A" ptt start >/dev/null; "$A" ptt cancel >/dev/null
sleep 0.6; "$A" ptt start >/dev/null; sleep 0.6; "$A" ptt cancel >/dev/null; sleep 0.3
got=$(python3 -I -c '
import json, sys
takes, now = [], None
for line in open(sys.argv[1]).read().split("\n")[int(sys.argv[2]):-1]:
    e = json.loads(line); p = e["payload"]
    phase = p if isinstance(p, str) else next(iter(p), "") if isinstance(p, dict) else ""
    if e["event"] == "PhaseEvent":
        if phase == "Starting": now = {"start": e["t_ms"]}; takes.append(now)
        elif phase == "Recording":
            # An open microphone records at once: no Starting was ever told.
            if now is None or "over" in now: now = {"start": e["t_ms"]}; takes.append(now)
            now.setdefault("recording", e["t_ms"])
        elif now is not None: now.setdefault("over", e["t_ms"])
    elif e["event"] == "Cue" and p == "Start":
        if now is None or "over" in now: takes.append("late start sound")
        else: now["sound"] = e["t_ms"]
short, full = takes if len(takes) == 2 and "late start sound" not in takes else ({}, {})
gap = full.get("sound", 0) - full.get("recording", 9e9)
ok = "over" in short and "sound" not in short and gap >= 100 and full["recording"] - full["start"] < gap
print("ok" if ok else "bad", takes)' "$VF_AGENT_DATA/e2e/events.jsonl" "$m")
[[ $got = ok* ]] && pred PASS mic.only_the_start_sound_waits "$got" || pred FAIL mic.only_the_start_sound_waits "$got"

# It opens slowly: no pill says "recording" before the first sound. Then it is pulled out while somebody talks.
call fake_mic '{"path":null}' >/dev/null; m=$("$A" mark)
call fake_mic "{\"path\":\"$CLIP\",\"delay_ms\":1500}" >/dev/null
"$A" ptt start >/dev/null
"$A" wait PhaseEvent --contains Recording --since "$m" --timeout 10 >/dev/null
got=$(python3 -I -c '
import json, sys
at = {}
for line in open(sys.argv[1]).read().split("\n")[int(sys.argv[2]):-1]:
    e = json.loads(line)
    if e["event"] == "PhaseEvent" and isinstance(e["payload"], dict): at.setdefault(next(iter(e["payload"])), e["t_ms"])
print("ok" if at.get("Recording", 0) - at.get("Starting", 9e9) > 700 else "bad", at)' "$VF_AGENT_DATA/e2e/events.jsonl" "$m")
[[ $got = ok* ]] && pred PASS mic.never_claims_to_listen_early "$got" || pred FAIL mic.never_claims_to_listen_early "$got"
sleep 3; n=$(sink_size)
call fake_mic '{"path":null}' >/dev/null
"$A" wait TakeEvent --contains MicLost --since "$m" --timeout 60 >/dev/null
row_is mic.unplugged_take_is_kept "$(newest)" MicLost 2500 "$n"
pill_says pill.microphone_went_away "$m" "Recording Writing Kept:MicLost"
kept_proof=$(mic_is 'p')

# Our own start sound, as loud as the file is, is not a word.
row_is takes.the_start_sound_is_not_a_word "$(take "$ROOT/app/src-tauri/cues/start.wav" stop)" '"Empty"' 500 "$n"

call deafen '{"decodes":1}' >/dev/null
pm=$("$A" mark); n=$(sink_size); missed=$(take "$CLIP" stop)
pill_says pill.no_words "$pm" "Recording Writing NoWords:kept"
row_is takes.missed_speech_is_not_silence "$missed" MissedSpeech 3300 "$n"
retry takes.retry_missed_speech "$missed"

# One short phrase twice with much quiet around it: the model answers nothing for all of it, and the words for each part alone.
# It is on a knife's edge (it hears them at once in one take of seven), so there are three tries for a second look.
DROWNED=$VF_AGENT_DATA/drowned.wav
python3 -I -c "
import sys,wave
with wave.open(sys.argv[1]) as r: p, pcm = r.getparams(), r.readframes(r.getnframes())
at = lambda ms: ms * p.framerate // 1000 * p.sampwidth * p.nchannels
word, quiet = pcm[at(7070):at(7750)], lambda ms: b'\0' * at(ms)
with wave.open(sys.argv[2],'wb') as w: w.setparams(p); w.writeframes(quiet(1500) + word + quiet(1200) + word + quiet(2000))" "$JFK" "$DROWNED"
both() { python3 -I -c 'import re,sys; sys.exit(len(re.findall(r"\byou\b", sys.argv[1].lower())) != 2)' "$1"; }
looks() { grep -c "in a second look at 2 parts" "$VF_AGENT_DATA/logs/speech.log" || true; }
before=$(looks)
for _ in 1 2 3; do
  drowned=$(take "$DROWNED" stop); text=$(field "$drowned" pasted)
  both "$text" && [ "$(looks)" = "$before" ] || break
done
if ! both "$text"; then pred FAIL takes.drowned_words_are_found "text=\"$text\" $drowned"
elif [ "$(looks)" = "$before" ]; then pred FAIL takes.drowned_words_are_found "no second look in three takes: use another clip. text=\"$text\""
else
  looked=$(grep "in a second look at 2 parts" "$VF_AGENT_DATA/logs/speech.log" | tail -1)
  pred PASS takes.drowned_words_are_found "text=\"$text\" ${looked##*: }"
fi
call deafen '{"decodes":1}' >/dev/null
drowned=$(take "$DROWNED" stop)
call history_retranscribe "{\"id\":$(field "$drowned" id),\"model\":null}" >/dev/null
text=$(field "$(newest)" pasted)
[[ $(field "$drowned" outcome) == *MissedSpeech* ]] && both "$text" && pred PASS takes.retry_drowned_words "text=\"$text\"" ||
  pred FAIL takes.retry_drowned_words "$drowned text=\"$text\""

pm=$("$A" mark); n=$(sink_size); cancelled=$(take "$CLIP" cancel)
pill_says pill.cancel_shows_nothing "$pm" "Recording Hidden"
row_is takes.cancel_keeps_audio "$cancelled" Cancelled 3300 "$n"
retry takes.retry_cancelled "$cancelled"

set_history "keep_audio=False"
row_is takes.switch_off_drops_delivered_audio "$(take "$CLIP" stop)" Delivered 0
row_is takes.switch_off_keeps_cancelled_audio "$(take "$CLIP" cancel)" Cancelled 3300
set_history "keep_audio=True"

# The audio file cannot be made: the take fails at once, says so, and the next one works.
chmod 500 "$VF_AGENT_DATA/takes"; m=$("$A" mark)
"$A" ptt start --audio-file "$CLIP" >/dev/null
"$A" wait TakeEvent --contains Failed --contains notice --since "$m" --timeout 10 >/dev/null
chmod 700 "$VF_AGENT_DATA/takes"
pill_says pill.nothing_was_kept "$m" "NoText:lost"
row_is takes.no_audio_file_fails_at_once "$(newest)" Failed 0
row_is takes.next_take_after_a_failure "$(take "$CLIP" stop)" Delivered 3300

# Three sentences with 1.5 s between them, longer than one decode holds (28 s): the row has the pauses and the loudness.
LONG=$VF_AGENT_DATA/long.wav
python3 -I -c "
import sys,wave
with wave.open(sys.argv[1]) as r: p, pcm = r.getparams(), r.readframes(r.getnframes())
gap = b'\0' * (p.framerate * 3 // 2 * p.sampwidth * p.nchannels)
with wave.open(sys.argv[2],'wb') as w: w.setparams(p); w.writeframes(pcm + gap + pcm + gap + pcm)" "$JFK" "$LONG"
long=$(m=$("$A" mark); "$A" ptt start --audio-file "$LONG" >/dev/null
  "$A" wait AudioFileEnd --contains Dictation --since "$m" --timeout 60 >/dev/null; "$A" ptt stop >/dev/null
  "$A" wait TakeEvent --since "$m" --timeout 90 >/dev/null; newest)
got=$(python3 -I -c '
import json, sqlite3, sys
row = json.loads(sys.argv[1])
levels = sqlite3.connect(f"file:{sys.argv[2]}?mode=ro", uri=True).execute("SELECT levels FROM dictations WHERE id = ?", [row["id"]]).fetchone()[0] or b""
words, pauses = len(row["raw"].split()), row["pauses"]
at = [(p["word"], p["at_ms"]) for p in pauses]
ok = at and at == sorted(set(at)) and all(0 < w < words and 8000 <= ms < row["audio_ms"] for w, ms in at) and len(levels) == 256 and max(levels) > 100 > min(levels)
print("ok" if ok else "bad", f"{words} words, pauses {at}, {len(levels)} levels")' "$long" "$VF_AGENT_DATA/voiceflow.db" 2>&1)
[[ $got = ok* ]] && pred PASS takes.pauses_and_loudness "$got" || pred FAIL takes.pauses_and_loudness "$got"

# The second press of take 1 is still down when its text is ready; take 2 starts with the other talk key.
n=$(sink_size); m=$("$A" mark)
key true "\"audio\":\"$CLIP\""; sleep 0.1; key false
"$A" wait AudioFileEnd --contains Dictation --since "$m" --timeout 20 >/dev/null
key true
"$A" wait PhaseEvent --contains Delivering --since "$m" --timeout 30 >/dev/null
m=$("$A" mark)
call hotkey "{\"action\":\"hold-language\",\"down\":true,\"audio\":\"$CLIP\"}" | grep -q '"ok"' || say "INFO the language key was refused"
key false
"$A" wait AudioFileEnd --contains Dictation --since "$m" --timeout 20 >/dev/null || say "INFO the second take never recorded"
during=$(($(sink_size) - n))
call hotkey '{"action":"hold-language","down":false}' >/dev/null
"$A" wait PhaseEvent --contains '"Idle"' --since "$m" --timeout 60 >/dev/null
got=$(tail -c +$((n + 1)) "$SINK" | tr '\033' '^')
both=$(grep -o "fellow Ameri[ck]ans" <<<"$got" | wc -l)
[ "$both" = 2 ] && [ "$during" = 0 ] && [[ $got != *^* ]] && pred PASS takes.hold_during_a_paste "\"$got\"" ||
  pred FAIL takes.hold_during_a_paste "$both texts, $during bytes pasted while the key was down: \"$got\""

n=$(sink_size); m=$("$A" mark)
"$A" ptt start --audio-file "$JFK" >/dev/null
"$A" wait PhaseEvent --contains Recording --since "$m" --timeout 10 >/dev/null
sleep 8
# A page that loads now has missed every event of this take.
now=$(call pill_state)
echo "$now" | jq_py 'r=d["ok"]["pill"]["Recording"]; sys.exit(not 7500 <= r["elapsed_ms"] <= 10000)' 2>/dev/null &&
  pred PASS pill.asked_mid_take "$now" || pred FAIL pill.asked_mid_take "$now"
kill -9 "$(sed -n 's/^app=//p' "$VF_AGENT_DATA/e2e/pids")"
"$A" stop >/dev/null 2>&1
m=$("$A" mark)
"$A" start "$VF_AGENT_DATA" >"$RES/restart.txt" 2>&1 || { pred FAIL takes.crash "no restart: $(tail -1 "$RES/restart.txt")"; exit 1; }
"$A" wait TakeEvent --contains Restart --since "$m" --timeout 90 >/dev/null || say "INFO no TakeEvent after the restart"
lost=$(newest)
pill_says pill.recovered "$m" "Kept:Restart"
[[ $(field "$lost" pasted) == *"fellow Ameri"[ck]ans* ]] && row_is takes.killed_after_8_s "$lost" Restart 7000 "$n" ||
  pred FAIL takes.killed_after_8_s "$lost"
[ -n "$kept_proof" ] && [ "$(mic_is 'p')" = "$kept_proof" ] && pred PASS mic.a_restart_keeps_the_count "$kept_proof" ||
  pred FAIL mic.a_restart_keeps_the_count "$kept_proof before, $(mic_is 'p') after"
running=$(call history_list '{"query":{"search":null,"offset":0,"limit":0}}' | jq_py 'print(sum(x.get("outcome") is None for x in d["ok"]["items"]))')
[ "$running" = 0 ] && pred PASS takes.every_row_has_an_outcome || pred FAIL takes.every_row_has_an_outcome "$running rows without one"

leaks=$(grep -rniE "fellow|ameri[ck]ans|settings ?fields|orrery" "$VF_AGENT_DATA/logs" "$VF_AGENT_DATA/e2e/app.log" | cut -c1-200 | head -3)
[ -s "$VF_AGENT_DATA/logs/voiceflow.log" ] && [ -z "$leaks" ] && pred PASS logs.no_dictated_text || pred FAIL logs.no_dictated_text "${leaks:-no log file}"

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
app_pid() { sed -n 's/^app=//p' "$VF_AGENT_DATA/e2e/pids"; }
now_ms() { date +%s%3N; }
recording() { call recording_get "{\"id\":$1}" | jq_py 'print(json.dumps(d.get("ok",{}).get("recording",{})))'; }
start_meeting() { call meeting_start "{\"mic\":\"file:$SILENCE\",\"loopback\":\"file:$JFK\"}" | jq_py 'print(d.get("ok",""))'; }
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
writing() { "$A" wait JobEvent --contains Transcribe --contains Running --contains "\"id\":$full," --since "$m" --timeout 90 >/dev/null; }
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

# One speech worker for everything. The transcript of a long file is under way while somebody dictates.
worker() { call stt_worker | jq_py "w=d['ok']; print($1)"; }
workers() { pgrep -P "$(app_pid)" -f 'stt-worker' | wc -l; }
said_once() { [ "$(tail -c +$(($1 + 1)) "$SINK" | grep -oE "fellow Ameri[ck]ans" | wc -l)" = 1 ]; }
tail_ms() { python3 -I -c 'import json,sys; x=json.loads(sys.argv[1]); print(sum(x.get(k) or 0 for k in ("t_tail_ms","t_rules_ms","t_paste_ms")))' "$1"; }
BIG=$VF_AGENT_DATA/big.wav
python3 -I -c "
import sys,wave
with wave.open(sys.argv[1]) as r: p, pcm = r.getparams(), r.readframes(r.getnframes())
with wave.open(sys.argv[2],'wb') as w: w.setparams(p); [w.writeframes(pcm) for _ in range(60)]" "$JFK" "$BIG"
idle=$(tail_ms "$(take "$CLIP" stop)")
full=$(call recording_import "{\"path\":\"$BIG\"}" | jq_py 'print(d["ok"]["id"])')
m=$("$A" mark); call recording_transcribe "{\"id\":$full,\"model\":null}" >/dev/null; writing
job_runs() { [[ $(field "$(recording "$full")" transcript) == *Running* ]]; }
n=$(sink_size); r=$(take "$CLIP" stop); busy=$(tail_ms "$r")
got="$busy ms from release to text, $idle ms when idle, $(workers) worker"
said_once "$n" && job_runs && [ "$(workers)" = 1 ] && [ "$busy" -le $((idle + 1000)) ] && pred PASS worker.dictation_beside_a_transcript "$got" ||
  pred FAIL worker.dictation_beside_a_transcript "$got; $r; $(recording "$full")"

# worker_fails <name> <signal>: the worker gets it 1 s into a take. The text still comes, once, and soon.
worker_fails() {
  local pid before t m r
  pid=$(worker 'w["pid"]'); before=$(worker 'w["restarts"]'); n=$(sink_size); m=$("$A" mark)
  "$A" ptt start --audio-file "$CLIP" >/dev/null
  sleep 1
  [ "$(ps -o ppid= -p "$pid" | tr -d ' ')" = "$(app_pid)" ] && kill "$2" "$pid" || say "INFO $1: $pid is not our worker"
  "$A" wait AudioFileEnd --contains Dictation --since "$m" --timeout 30 >/dev/null
  t=$(now_ms); "$A" ptt stop >/dev/null
  "$A" wait TakeEvent --since "$m" --timeout 90 >/dev/null
  t=$(($(now_ms) - t)); r=$(newest)
  got="$t ms to the text, restarts $before then $(worker 'w["restarts"]'), outcome=$(field "$r" outcome)"
  said_once "$n" && [[ $(field "$r" outcome) == *Delivered* ]] && [ "$t" -le 20000 ] && ! kill -0 "$pid" 2>/dev/null &&
    [ "$(worker 'w["restarts"]')" = $((before + 1)) ] && pred PASS "$1" "$got" || pred FAIL "$1" "$got; $r"
}
worker_fails worker.killed_during_a_take -9
job_runs || say "INFO the transcript was over before the worker was stopped"
worker_fails worker.stopped_during_a_take -STOP
"$A" wait JobEvent --contains Transcribe --contains '"Done"' --contains "\"id\":$full," --since "$m" --timeout 400 >/dev/null
got=$(call recording_get "{\"id\":$full}" | jq_py '
r, s = d["ok"]["recording"], d["ok"]["segments"]
n = sum(x["text"].count("fellow") for x in s)
print("ok" if r["transcript"] == "Done" and n == 60 else "bad", r["transcript"], n, "of 60 sentences")')
[[ $got = ok* ]] && [ -z "$(find "$VF_AGENT_DATA/recordings" -name '*.pieces*')" ] && pred PASS worker.transcript_survives_both "$got" ||
  pred FAIL worker.transcript_survives_both "$got $(find "$VF_AGENT_DATA/recordings" -name '*.pieces*')"

pid=$(worker 'w["pid"]'); call unload_after_ms '{"ms":1500}' >/dev/null
for _ in $(seq 50); do [ "$(worker 'w["pid"]')" = None ] && break; sleep 0.2; done
[ "$(worker 'w["pid"]')" = None ] && [ "$(workers)" = 0 ] && ! kill -0 "$pid" 2>/dev/null && pred PASS worker.leaves_when_idle ||
  pred FAIL worker.leaves_when_idle "$(call stt_worker), $(workers) running"
call unload_after_ms '{"ms":0}' >/dev/null
n=$(sink_size); r=$(take "$CLIP" stop)
said_once "$n" && row_is worker.the_next_take_brings_it_back "$r" Delivered 3300 || pred FAIL worker.the_next_take_brings_it_back "$r"

grep -E "ERROR|panicked" "$VF_AGENT_DATA/e2e/app.log" | head -5 | sed 's/^/INFO app.log: /' | tee -a "$SUMMARY"

# Setup, step 3, on a data dir where setup is not done: the key works before the speech model is there, that take is
# kept, and it is written down when the model arrives. Then a dictation through the key gives its text. This does not cover
# the page (vitest and scripts/setup-shots.mjs do), a real download, a real microphone or a real paste (LAPTOP-CHECKS.md).
MAIN_DATA=$VF_AGENT_DATA
MODELS_FROM=$MAIN_DATA/models
out=$(VF_AGENT_MODELS=0 "$A" start 2>&1)
SETUP_DATA=$(echo "$out" | sed -n 's/^DATA=//p')
if [ -z "$SETUP_DATA" ]; then
  pred FAIL setup.launch "$out"
else
  VF_AGENT_DATA=$SETUP_DATA
  SINK=$SETUP_DATA/e2e/delivered.txt
  # set_settings and not select_model, which would download from the network.
  s=$(call get_settings)
  call set_settings "$(echo "$s" | jq_py "s=d['ok']; s['stt'].update(model='$MODEL_ID', compute='Cpu'); print(json.dumps({'settings': s}))")" >/dev/null
  here=$(call list_models | jq_py 'print(*[r["status"] for r in d["ok"] if r["selected"]])')
  [ "$(echo "$s" | jq_py 'print(d["ok"]["general"]["onboarding_done"])')" = False ] && [ "$here" = Missing ] &&
    pred PASS setup.not_done_and_no_model || pred FAIL setup.not_done_and_no_model "model $here"

  waiting_take() { # one hold of the talk key without a speech model; prints its row
    local m; m=$("$A" mark)
    key true "\"audio\":\"$1\""
    "$A" wait AudioFileEnd --contains Dictation --since "$m" --timeout 20 >/dev/null
    key false
    "$A" wait TakeEvent --since "$m" --timeout 30 >/dev/null || { echo '{}'; return; }
    newest
  }
  by_id() { call history_list '{"query":{"search":null,"offset":0,"limit":0}}' | jq_py "print(json.dumps(next((x for x in d['ok']['items'] if x['id'] == $1), {})))"; }
  TAP=$MAIN_DATA/tap.wav
  python3 -I -c "
import array,random,sys,wave
random.seed(3); w=wave.open(sys.argv[1],'wb'); w.setnchannels(1); w.setsampwidth(2); w.setframerate(16000)
w.writeframes(array.array('h', (random.randint(-60,60) for _ in range(12800))).tobytes()); w.close()" "$TAP"
  n=$(sink_size)
  spoken=$(waiting_take "$CLIP"); low=$(waiting_take "$QUIET"); tap=$(waiting_take "$TAP")
  row_is setup.kept_while_the_model_is_missing "$spoken" "is not downloaded" 3300 "$n"
  row_is setup.quiet_one_is_kept_too "$low" "is not downloaded" 3300 "$n"
  row_is setup.empty_tap_is_kept_too "$tap" "is not downloaded" 700 "$n"

  # Step 2: no microphone, then one is connected and the user presses Look again before the app noticed it.
  none=$(call mic_test '{"on":true}' 2>&1); call fake_mic "{\"path\":\"$CLIP\",\"told\":false}" >/dev/null
  late=$(call mic_test '{"on":true}' 2>&1); open=$(mic_is 'o["open"]'); call mic_test '{"on":false}' >/dev/null
  [[ $none == *no_mic* && $late != *err* && $open = True ]] && pred PASS setup.microphone_connected_late "$none, then $late" ||
    pred FAIL setup.microphone_connected_late "$none, then $late, open $open"
  call fake_mic '{"path":null}' >/dev/null

  # The model arrives. Both files are there before the call, so nothing is fetched.
  cp -P "$MODELS_FROM"/*.gguf "$SETUP_DATA/models/"
  if [ "$(call list_models | jq_py 'print(*[r["status"] for r in d["ok"] if r["selected"]])')" = Ready ]; then
    m=$("$A" mark)
    call download_model "{\"id\":\"$MODEL_ID\"}" >/dev/null
    # Oldest first, so the tap comes last.
    "$A" wait TakeEvent --contains "\"id\":$(field "$tap" id)," --since "$m" --timeout 60 >/dev/null || say "INFO no TakeEvent after the model arrived"
    written() { # written <name> <row before>: its text is in history now, and nowhere else
      local row; row=$(by_id "$(field "$2" id)")
      [[ $(field "$row" pasted) == *"fellow Ameri"[ck]ans* ]] && row_is "$1" "$row" Retry 3300 "$n" || pred FAIL "$1" "$row"
    }
    written setup.written_when_the_model_arrives "$spoken"
    # The speech worker's own rules hold here too: a voice the gate misses is written, and no words are made up.
    written setup.quiet_one_is_written "$low"
    row=$(by_id "$(field "$tap" id)")
    [ -z "$(field "$row" raw)" ] && row_is setup.empty_tap_stays_empty "$row" Empty 700 "$n" || pred FAIL setup.empty_tap_stays_empty "$row"
    hotkey_take setup.key_voice_text hold 0
  else
    pred FAIL setup.written_when_the_model_arrives "the linked model is not Ready"
  fi
  end_setup
  VF_AGENT_DATA=$MAIN_DATA
fi

# Pasting on GNOME and KDE: the app is told the facts of such a desktop (VOICEFLOW_FACTS) and picks its way to paste from
# them. The desktop in memory takes keys only by the ways that are there. Not covered: real keys, the real question of the
# desktop, a real window in front (vf-output's tests use stand-ins, LAPTOP-CHECKS.md U17 has the rest).
on_desktop() { # on_desktop <name> <facts>
  local out
  SETUP_NAME=$1
  out=$(VOICEFLOW_FACTS=$2 "$A" start 2>&1)
  SETUP_DATA=$(echo "$out" | sed -n 's/^DATA=//p')
  [ -n "$SETUP_DATA" ] || { pred FAIL "$1.launch" "$out"; return 1; }
  VF_AGENT_DATA=$SETUP_DATA
  SINK=$SETUP_DATA/e2e/delivered.txt
  call set_settings "$(call get_settings | jq_py "s=d['ok']; s['stt']['compute']='Cpu'; print(json.dumps({'settings': s}))")" >/dev/null
  call select_model "{\"id\":\"$MODEL_ID\"}" | grep -q '"ok"' || { pred FAIL "$1.model"; return 1; }
}
says_of_pasting() { # says_of_pasting <name> <state method fix>: the paste row of the system check
  local got
  got=$(call get_capabilities | jq_py 'r=next(r for r in d["ok"]["rows"] if r["capability"] == "paste"); print(r["state"], r["method"], *(r["fix"] or ["nothing"]))')
  [ "$got" = "$2" ] && pred PASS "$1" "$got" || pred FAIL "$1" "want $2, got $got"
}
pastes_by() { # pastes_by <name> <method>
  local r n before bad=
  before=$(clip_has) # comes back after a paste that landed; a refused one before this left its text there
  pm=$("$A" mark); n=$(sink_size); r=$(take "$CLIP" stop)
  [ -n "$(field "$r" pasted)" ] && [ "$(tail -c +$((n + 1)) "$SINK")" = "$(field "$r" pasted)" ] || bad="the window did not get the text"
  deliver_is "$1" "$r" "x == {'Pasted': {'method': '$2'}}" "$bad" "$before"
  pill_says "$1.pill" "$pm" "Recording Writing Sent Hidden"
}
only_copies() { # only_copies <name> <part of the reason>
  local r n bad=
  pm=$("$A" mark); n=$(sink_size); r=$(take "$CLIP" stop)
  [ -n "$(field "$r" pasted)" ] && [ "$(sink_size)" = "$n" ] || bad="no text, or a window got it"
  deliver_is "$1" "$r" "'$2' in x['NotPasted']['reason']" "$bad" "$(field "$r" pasted)"
  pill_says "$1.pill" "$pm" "Recording Writing Copied:CtrlV:failed"
}
CLIP=$MAIN_DATA/clip.wav
for name in GNOME KDE; do
  low=desktop.${name,,}
  facts="\"session_type\":\"wayland\",\"wayland_display\":true,\"desktop\":\"$name\""
  if on_desktop "$low.package" "{$facts,\"uinput_writable\":true,\"portal\":{\"running\":true,\"remote_desktop\":7}}"; then
    says_of_pasting "$low.package.check" "Ok Uinput nothing"
    pastes_by "$low.package.paste" Uinput
  fi
  end_setup
  if on_desktop "$low.appimage" "{$facts,\"portal\":{\"running\":true,\"remote_desktop\":7}}"; then
    says_of_pasting "$low.appimage.check" "Missing RemoteDesktop Allow"
    only_copies "$low.appimage.not_allowed_yet" "has not allowed"
    call allow_paste >/dev/null
    says_of_pasting "$low.appimage.check_after" "Ok RemoteDesktop nothing"
    pastes_by "$low.appimage.paste" RemoteDesktop
  fi
  end_setup
done
# The desktop reports the app's own Ctrl V as the talk key: no new take may start from it. A talk key the paste can't press
# shows that the desktop really does report it: that take finds no microphone.
hears_itself() { # hears_itself <talk key as JSON>: one dictation with that talk key; sets pm
  call set_settings "$(call get_settings | jq_py "s=d['ok']; s['hotkeys']['hold']=$1; print(json.dumps({'settings': s}))")" >/dev/null
  pm=$("$A" mark); take "$CLIP" stop >/dev/null
}
if VOICEFLOW_HEARS_ITSELF=1 on_desktop desktop.own_keys "{$facts,\"uinput_writable\":true,\"portal\":{\"running\":true}}"; then
  hears_itself "['Ctrl', {'Char': 'v'}]"
  sleep 1
  pill_says desktop.own_keys.start_nothing "$pm" "Recording Writing Sent Hidden"
  hears_itself "['Ctrl', 'Super']"
  "$A" wait PillEvent --contains NoMic --since "$pm" --timeout 10 >/dev/null &&
    pred PASS desktop.own_keys.another_key_does || pred FAIL desktop.own_keys.another_key_does "the desktop did not report the keys"
fi
end_setup
if on_desktop desktop.no_way "{$facts,\"portal\":{\"running\":true}}"; then
  says_of_pasting desktop.no_way.check "Missing None Command"
  only_copies desktop.no_way.copies "could not press"
fi
end_setup
VF_AGENT_DATA=$MAIN_DATA

# It calls the app's own commands too, so it goes stale when one of them changes. Only CI used to run it.
if [ "${VF_AGENT_SKIP_BUILD:-0}" = 1 ]; then
  say "INFO isolation not run: it needs builds of its own"
elif "$ROOT/scripts/ci/check-isolation.sh" >"$RES/isolation.log" 2>&1; then
  pred PASS isolation "$(grep -c '^PASS' "$RES/isolation.log") checks of a dev build beside a release build"
else
  pred FAIL isolation "$(grep '^FAIL' "$RES/isolation.log" || tail -3 "$RES/isolation.log")"
fi
