#!/usr/bin/env bash
# What leaves the machine, what a report has in it, and what "Erase everything" leaves. Drives the headless app on
# throwaway folders; scripts/agent-e2e.sh runs it, and it runs alone. Needs the speech model, python3 and strace.
#   scripts/e2e-privacy.sh [RESULTS_DIR]      env: VF_AGENT_BIN, CARGO_TARGET_DIR, VF_AGENT_JFK (as scripts/agent-e2e.sh)
#   scripts/e2e-privacy.sh --self-test        only proves that the two ways to watch the network work; needs no app
# 1. A dictation in a process that the kernel gives no internet socket. The nearest thing to a computer without a network
#    that needs no rights; the run in an empty network namespace is in docs/v2/LAPTOP-CHECKS.md.
# 2. The words that the pill shows while somebody talks are kept nowhere. With "Stay offline" on, strace sees no internet address and a local server no connection, whatever is pressed. With it
#    off, both see one, so they do count.
# Prints PASS/FAIL lines; exits 0 only when all pass.
set -uo pipefail
ROOT=$(cd "$(dirname "$0")/.." && pwd)
A=$ROOT/scripts/vf-agent
JFK=${VF_AGENT_JFK:-$HOME/.cache/voiceflow-test-models/jfk.wav}
MODEL_ID=cohere-2-nano-q4
MARK=orrery
KEY=sk-test-$MARK
SAID="The brass $MARK hums."
bad=0
pass() { echo "PASS privacy.$*"; }
fail() { echo "FAIL privacy.$*"; bad=1; }
is() { if [ "$2" = "$3" ]; then pass "$1 ${4:+:: $4}"; else fail "$1 :: want '$3', got '$2' ${4:-}"; fi; }

work=$(mktemp -d /tmp/vf-e2e-privacy.XXXXXX)
D=$work/data
SERVER_PID=""
finish() {
  [ -f "$D/e2e/pids" ] && "$A" stop "$D" >/dev/null 2>&1
  [ -n "$SERVER_PID" ] && kill "$SERVER_PID" 2>/dev/null
  rm -rf "$work"
}
trap finish EXIT

# Runs a program that can't have an internet socket: socket(AF_INET or AF_INET6) fails with "network is unreachable".
cat >"$work/nonet.py" <<'PY'
import ctypes, os, platform, struct, sys
arch, socket = {"x86_64": (0xC000003E, 41), "aarch64": (0xC00000B7, 198)}[platform.machine()]
LD, JEQ, RET, ALLOW, DENY = 0x20, 0x15, 0x06, 0x7FFF0000, 0x00050000 | 101
rules = [(LD, 0, 0, 4), (JEQ, 0, 6, arch), (LD, 0, 0, 0), (JEQ, 0, 4, socket), (LD, 0, 0, 16), (JEQ, 1, 0, 2), (JEQ, 0, 1, 10), (RET, 0, 0, DENY), (RET, 0, 0, ALLOW)]
code = ctypes.create_string_buffer(b"".join(struct.pack("HBBI", *r) for r in rules))
class Prog(ctypes.Structure):
    _fields_ = [("len", ctypes.c_ushort), ("filter", ctypes.c_void_p)]
prog = Prog(len(rules), ctypes.addressof(code))
libc = ctypes.CDLL(None, use_errno=True)
if libc.prctl(38, 1, 0, 0, 0) or libc.prctl(22, 2, ctypes.byref(prog), 0, 0): sys.exit("no seccomp: %s" % os.strerror(ctypes.get_errno()))
os.execv(sys.argv[1], sys.argv[1:])
PY
TRACE=$work/net.trace
watched() { strace -f -qq -s 0 -e trace=connect,sendto,sendmsg,sendmmsg -e signal=none -o "$TRACE" "$@"; }
# Everything sent to an internet address, a name lookup too.
seen() { grep -cE 'sa_family=AF_INET' "$TRACE" 2>/dev/null; }

# A server that counts connections and answers like an AI service. Under /bad its error quotes what it was sent, and
# under /slow it takes longer than anybody waits.
python3 -I -c "
import http.server, json, re, sys, time
class S(http.server.ThreadingHTTPServer):
    def get_request(self):
        got = super().get_request(); open(sys.argv[1], 'a').write('x'); return got
class H(http.server.BaseHTTPRequestHandler):
    def reply(self, code, body):
        body = json.dumps(body).encode()
        self.send_response(code); self.send_header('content-length', str(len(body))); self.end_headers(); self.wfile.write(body)
    def do_GET(self): self.reply(200, {'data': [{'id': 'm'}]})
    def do_POST(self):
        said = json.loads(self.rfile.read(int(self.headers['content-length'])))['messages'][-1]['content']
        said = re.sub('</?transcript>', '', said).strip()
        if self.path.startswith('/slow'): open(sys.argv[1] + '.slow', 'a').write('x'); time.sleep(40)
        if self.path.startswith('/bad'): self.reply(400, {'error': {'message': 'cannot process: ' + said}})
        else: self.reply(200, {'choices': [{'message': {'content': said + '!'}, 'finish_reason': 'stop'}]})
    def log_message(self, *a): pass
s = S(('127.0.0.1', 0), H); print(s.server_port, flush=True); s.serve_forever()" "$work/hits" >"$work/port" 2>/dev/null &
SERVER_PID=$!
: >"$work/hits"
for _ in $(seq 50); do [ -s "$work/port" ] && break; sleep 0.1; done
PORT=$(cat "$work/port")
hits() { stat -c %s "$work/hits"; }

# The two instruments, on a program that does use the network.
GET="import urllib.request as u; print(u.urlopen('http://127.0.0.1:$PORT/good/models').status)"
py=$(command -v python3)
is no_socket_means_no_network "$(python3 -I "$work/nonet.py" "$py" -I -c "$GET" 2>&1 | grep -o 'Network is unreachable' | head -1) $(hits)" "Network is unreachable 0"
is strace_and_server_see_a_request "$(watched "$py" -I -c "$GET") $(($(seen) > 0)) $(hits)" "200 1 1"
[ "${1:-}" = --self-test ] && exit "$bad"

res=${1:-$(mktemp -d /tmp/vf-e2e-privacy-results.XXXXXX)}
mkdir -p "$res"
case ${VF_AGENT_PROFILE:-dev} in dev) sub=debug ;; *) sub=$VF_AGENT_PROFILE ;; esac
REAL=$(realpath "${VF_AGENT_BIN:-${CARGO_TARGET_DIR:-$ROOT/target}/$sub/voiceflow}")
cat >"$work/voiceflow" <<EOF
#!/bin/sh
case " \$* " in *" --headless "*) ;; *) exec "$REAL" "\$@" ;; esac
case \$VF_NET in
  none) exec python3 -I "$work/nonet.py" "$REAL" "\$@" ;;
  watched) exec strace -f -qq -s 0 -e trace=connect,sendto,sendmsg,sendmmsg -e signal=none -o "$TRACE" "$REAL" "\$@" ;;
esac
exec "$REAL" "\$@"
EOF
chmod +x "$work/voiceflow"
export VF_AGENT_BIN=$work/voiceflow VF_AGENT_DATA=$D

start() { # start <none|watched>
  VF_NET=$1 "$A" start "$D" >"$res/start.txt" 2>&1 || { fail "start :: $(tail -3 "$res/start.txt" | tr '\n' ' ')"; exit 1; }
}
stop() { cp "$D/e2e/app.log" "$res/app-$1.log" 2>/dev/null; "$A" stop "$D" >/dev/null 2>&1; }
call() { "$A" call "$@" 2>&1; }
py() { python3 -I -c "import json,sys; d=json.load(sys.stdin); $1"; }
change() { call set_settings "$(call get_settings | py "s=d['ok']; $1; print(json.dumps({'settings': s}))")" >/dev/null; }
code() { py 'print(d.get("err",{}).get("code","done"))'; }
newest() { call history_list '{"query":{"search":null,"offset":0,"limit":0}}' | py 'x=max(d["ok"]["items"],key=lambda x:x["id"]); print(x["pasted"], json.dumps(x["sent_to"]), sep="|")'; }
take() { # take [words the speech model shall hear]: one dictation; prints its text and where the text went
  local m
  [ -n "${1:-}" ] && call hear "{\"text\":\"$1\"}" >/dev/null
  m=$("$A" mark)
  "$A" ptt start --audio-file "$CLIP" >/dev/null
  "$A" wait AudioFileEnd --contains Dictation --since "$m" --timeout 60 >/dev/null
  m=$("$A" mark)
  "$A" ptt stop >/dev/null
  "$A" wait TakeEvent --since "$m" --timeout 120 >/dev/null || { echo "never ended"; return; }
  newest
}
service() { # service <good|bad|slow>
  call provider_upsert "{\"provider\":{\"id\":\"fake-$1\",\"kind\":\"OpenAiCompatible\",\"name\":\"Fake\",\"base_url\":\"http://127.0.0.1:$PORT/$1\",\"default_model\":\"m\"},\"api_key\":\"$KEY\"}" >/dev/null
  change "s['text']['cleanup'].update(enabled=True, provider='fake-$1')"
}
CLIP=$work/clip.wav
python3 -I -c "
import sys,wave; r=wave.open(sys.argv[1]); w=wave.open(sys.argv[2],'wb'); w.setparams(r.getparams())
w.writeframes(r.readframes(int(r.getframerate()*3.3))); w.close()" "$JFK" "$CLIP"

# 1. No network at all.
start none
FRESH=$(call get_settings)
change "s['stt']['compute']='Cpu'"
call select_model "{\"id\":\"$MODEL_ID\"}" >/dev/null
got=$(take)
[[ $got == *"fellow Ameri"[ck]ans*'|"Nobody"' && $(grep -c '^Seccomp:.*2' "/proc/$(sed -n 's/^app=//p' "$D/e2e/pids")/status") = 1 ]] &&
  pass "dictates_without_a_network :: $got" || fail "dictates_without_a_network :: $got"
stop none

# 2. A network, and the switch.
start watched
call select_model "{\"id\":\"$MODEL_ID\"}" >/dev/null
service good
change "s['general']['offline']=True; s['meetings']['auto_summarize']=True"
before=$(hits); : >"$TRACE"
got=$(take)
[[ $got == *"fellow Ameri"[ck]ans*'|"Nobody"' && $got != *'!|'* ]] && pass "offline_take_is_whole :: $got" || fail "offline_take_is_whole :: $got"
m=$("$A" mark)
call meeting_start "{\"mic\":\"file:$CLIP\",\"loopback\":\"file:$CLIP\"}" >/dev/null
"$A" wait AudioFileEnd --contains Loopback --since "$m" --timeout 60 >/dev/null; sleep 0.5
rid=$(call meeting_stop | py 'print(d["ok"]["id"])')
"$A" wait JobEvent --contains Transcribe --contains '"Done"' --since "$m" --timeout 180 >/dev/null || fail "meeting_is_written_offline"
sleep 2 # for the summary that must not start
is offline_refuses "$(call provider_test '{"id":"fake-good"}' | code) $(call provider_models '{"id":"fake-good"}' | code) $(call recording_summarize "{\"id\":$rid}" | code) $(call download_model '{"id":"cohere-2-nano-q8"}' | code) $(call select_model '{"id":"cohere-2-nano-q8"}' | code)" "offline offline offline offline offline"
is a_refused_model_is_not_chosen "$(call get_settings | py 'print(d["ok"]["stt"]["model"])')" "$MODEL_ID"
cp "$TRACE" "$res/offline.trace"
is offline_connects_to_nothing "$(($(hits) - before)) $(seen)" "0 0" "connections to the server, internet addresses seen by strace"

change "s['general']['offline']=False; s['meetings']['auto_summarize']=False"
call provider_test '{"id":"fake-good"}' >/dev/null
[ "$(hits)" -gt "$before" ] && [ "$(seen)" -gt 0 ] && pass "online_is_counted" || fail "online_is_counted :: $(hits) after $before, strace $(seen)"
is take_names_the_service "$(take "$SAID")" "$SAID!|{\"Service\": \"Fake\"}"

# The switch moves while a take is under way. Every take ends once, as delivered, and is not kept waiting for a service.
offline() { change "s['general']['offline']=$1"; }
moving() { # moving <name> <service> <switch before> <recording|rewriting: when it moves> <want>: text|where|outcome|ends
  local m t ms got
  service "$2"; offline "$3"; : >"$work/hits.slow"
  call hear "{\"text\":\"$SAID\"}" >/dev/null
  m=$("$A" mark)
  "$A" ptt start --audio-file "$CLIP" >/dev/null
  "$A" wait AudioFileEnd --contains Dictation --since "$m" --timeout 60 >/dev/null
  [ "$4" = recording ] && { [ "$3" = True ] && offline False || offline True; }
  t=$(date +%s%3N)
  "$A" ptt stop >/dev/null
  if [ "$4" = rewriting ]; then
    for _ in $(seq 200); do [ -s "$work/hits.slow" ] && break; sleep 0.05; done
    [ -s "$work/hits.slow" ] || fail "$1.the_service_was_asked"
    t=$(date +%s%3N); offline True
  fi
  "$A" wait TakeEvent --since "$m" --timeout 60 >/dev/null
  ms=$(($(date +%s%3N) - t)); sleep 0.5
  got=$(call history_list '{"query":{"search":null,"offset":0,"limit":0}}' | py 'x=max(d["ok"]["items"],key=lambda x:x["id"]); print(x["pasted"], json.dumps(x["sent_to"]), json.dumps(x["outcome"]), sep="|")')
  got="$got|$(tail -n +$((m + 1)) "$D/e2e/events.jsonl" | grep -c '"TakeEvent"')"
  [ "$ms" -lt 5000 ] || fail "$1.at_once :: $ms ms"
  is "$1" "$got" "$5" "$ms ms"
}
moving switched_on_while_recording slow False recording "$SAID|\"Nobody\"|\"Delivered\"|1"
moving switched_on_while_rewriting slow False rewriting "$SAID|{\"Service\": \"Fake\"}|\"Delivered\"|1"
moving switched_off_while_recording good True recording "$SAID!|{\"Service\": \"Fake\"}|\"Delivered\"|1"
moving offline_never_waits_for_a_service slow True never "$SAID|\"Nobody\"|\"Delivered\"|1"
offline False

# The words the pill shows while somebody talks. This take is cancelled, so nothing may be left of it but the test's own
# list of events, and nothing may show after it. "country" is said in this take only.
python3 -I -c "
import sys,wave; r=wave.open(sys.argv[1]); w=wave.open(sys.argv[2],'wb'); w.setparams(r.getparams())
r.readframes(int(r.getframerate()*5)); w.writeframes(r.readframes(r.getnframes())); w.close()" "$JFK" "$work/late.wav"
cancelled() { # did it show the word before the end, and how much did it show after it
  local m
  m=$("$A" mark)
  "$A" ptt start --audio-file "$work/late.wav" >/dev/null
  "$A" wait WordsEvent --contains country --since "$m" --timeout 20 >/dev/null
  "$A" ptt cancel >/dev/null; "$A" wait TakeEvent --since "$m" --timeout 60 >/dev/null; sleep 1.5
  tail -n +$((m + 1)) "$D/e2e/events.jsonl" | python3 -I -c '
import json, sys
seen = [(e["event"], json.dumps(e["payload"])) for e in map(json.loads, sys.stdin)]
end = next(i for i, (_, p) in enumerate(seen) if "Hidden" in p)
print(sum(e == "WordsEvent" and "country" in p for e, p in seen[:end]) > 0, sum(e == "WordsEvent" for e, _ in seen[end:]))'
}
# A machine that is busy for a moment shows no words in that take, and has to keep up once before the next one does.
for _ in 1 2 3; do shown=$(cancelled); [ "$shown" = "False 0" ] || break; done
is a_cancelled_take_showed_its_words "$shown" "True 0" "words before the end, after it"
is words_of_a_cancelled_take_are_nowhere "$(grep -rlaiE "country|ask not" "$D" --exclude=events.jsonl --exclude-dir=models | head -3)" ""

# 3. One word in every place that a log, a crash file or a report could take it from.
service bad
is take_names_the_service_that_failed "$(take "$SAID")" "$SAID|{\"Service\": \"Fake\"}"
call dictionary_upsert "{\"entry\":{\"id\":0,\"term\":\"$MARK\",\"heard_as\":[\"$MARK ee\"],\"kind\":\"Replacement\",\"expansion\":null,\"apps\":[],\"source\":\"Manual\",\"status\":\"Active\",\"stt_bias\":true,\"case_sensitive\":false,\"hits\":0,\"misses\":0,\"created_at\":\"2026-12-01T00:00:00Z\",\"last_used_at\":null}}" >/dev/null
call recording_update "{\"id\":$rid,\"title\":\"$MARK\",\"notes\":\"$MARK\"}" >/dev/null
call history_edit "$(call history_list '{"query":{"search":null,"offset":0,"limit":1}}' | py "print(json.dumps({'id': d['ok']['items'][0]['id'], 'fin': 'A new $MARK.'}))")" >/dev/null
call provider_test '{"id":"fake-bad"}' >/dev/null
call panic "{\"text\":\"$SAID caf\\u00e9\"}" >/dev/null
is no_crash_is_told_at_the_first_run "$(call crashed_before | tr -d ' ')" '{"ok":false}'
stop marked
# From here on the desktop is a GNOME that has to agree to a paste. Its token, as an earlier run would have kept it.
python3 -I - "$D/voiceflow.db" "token-$MARK" <<'PY'
import sqlite3, sys
db = sqlite3.connect(sys.argv[1])
db.execute("INSERT OR REPLACE INTO meta (key, value) VALUES ('paste_token', ?)", sys.argv[2:])
db.commit()
PY
token() { python3 -I -c 'import sqlite3,sys; print(*[v for (v,) in sqlite3.connect(sys.argv[1]).execute("SELECT value FROM meta WHERE key = ?", ["paste_token"])])' "$D/voiceflow.db"; }
pasting() { call get_capabilities | py 'print(next(r["state"] for r in d["ok"]["rows"] if r["capability"] == "paste"))'; }
export VOICEFLOW_FACTS='{"session_type":"wayland","wayland_display":true,"desktop":"GNOME","portal":{"running":true,"remote_desktop":7}}'
start watched
unset VOICEFLOW_FACTS
call allow_paste >/dev/null
is pasting_was_allowed "$(pasting) $(token)" "Ok token-$MARK"
is the_next_start_tells_of_the_crash "$(call crashed_before | tr -d ' ')" '{"ok":true}'
# A transcript that is not finished keeps its words in a file beside the audio.
python3 -I -c "
import sys,wave
with wave.open(sys.argv[1]) as r: p, pcm = r.getparams(), r.readframes(r.getnframes())
with wave.open(sys.argv[2],'wb') as w: w.setparams(p); [w.writeframes(pcm) for _ in range(60)]" "$JFK" "$work/long.wav"
unfinished() { # unfinished: starts a long transcript and waits for its first words; prints the meeting's id
  local id
  id=$(call recording_import "{\"path\":\"$work/long.wav\"}" | py 'print(d["ok"]["id"])')
  call recording_transcribe "{\"id\":$id,\"model\":null}" >/dev/null
  for _ in $(seq 300); do grep -q fellow "$D/recordings/$id.pieces" 2>/dev/null && break; sleep 0.2; done
  echo "$id"
}
words_of() { grep -l fellow "$D/recordings/$1".pieces* 2>/dev/null | wc -l; }
id=$(unfinished); cp "$D/recordings/$id.pieces" "$D/recordings/$id.pieces-new"; got=$(words_of "$id")
call recording_delete "{\"id\":$id}" >/dev/null; sleep 2
is deleting_a_meeting_takes_its_words "$got then $(words_of "$id")" "2 then 0"
id=$(unfinished)
is a_report_is_read_first "$(call report_save "{\"path\":\"$res/early.txt\"}" | code) $(ls "$res/early.txt" 2>/dev/null)" "not_shown "
call report_text | py 'sys.stdout.write(d["ok"])' >"$res/shown.txt"
call report_save "{\"path\":\"$res/report.txt\"}" >/dev/null
cmp -s "$res/shown.txt" "$res/report.txt" && pass "the_saved_report_is_the_shown_one" || fail "the_saved_report_is_the_shown_one"
missing=""
for part in "Version: " "System: " "Desktop: " "Updates: " "Speech model: $MODEL_ID" "hotkey: " "faults.rs:" "dictations, newest first" "delivered" "Log, the last" "Log of the speech worker"; do
  grep -qF -- "$part" "$res/report.txt" || missing="$missing [$part]"
done
is the_report_has_its_parts "$missing" ""
leaks=$(grep -rniE -- "$MARK|fellow|$KEY|$(printf %s "$HOME" | sed 's/[.]/\\./g')|café" "$res/report.txt" "$D/logs" "$D/e2e/app.log" | cut -c1-200 | head -3)
[ -s "$D/logs/voiceflow.log" ] && [ -s "$D/logs/crash-last.json" ] && [ -z "$leaks" ] && pass "no_words_in_logs_crash_or_report" ||
  fail "no_words_in_logs_crash_or_report :: ${leaks:-a log or the crash file is missing}"

# 4. Erase everything. A file outside, linked from inside, is somebody else's.
mkdir "$work/outside"; echo mine >"$work/outside/mine.wav"
ln -s "$work/outside/mine.wav" "$D/takes/link.wav"; ln -s "$work/outside" "$D/exports/folder"
grep -q "$KEY" "$D/secrets.json" || fail "the_key_was_stored"
is erase_wants_the_word "$(call reset_all '{"confirm":"yes","models":false}' | code)" invalid
m=$("$A" mark); "$A" ptt start --audio-file "$CLIP" >/dev/null
"$A" wait PhaseEvent --contains Recording --since "$m" --timeout 20 >/dev/null
is erase_waits_for_a_take "$(call reset_all '{"confirm":"RESET","models":false}' | code)" busy
"$A" ptt cancel >/dev/null; "$A" wait TakeEvent --since "$m" --timeout 60 >/dev/null
cp "$D/recordings/$id.pieces" "$D/recordings/$id.pieces-new"
is erase_finds_a_transcript_under_way "$(words_of "$id") $(call recording_get "{\"id\":$id}" | grep -c Running)" "2 1"
got=$(call reset_all '{"confirm":"RESET","models":false}')
is erase_says_what_a_link_led_to "$(py 'print(len(d["ok"]["left"]), all("links to another place" in l for l in d["ok"]["left"]))' <<<"$got")" "2 True" "$got"
is outside_is_untouched "$(cat "$work/outside/mine.wav")" mine
counts() { { call history_list '{"query":{"search":null,"offset":0,"limit":0}}'; call dictionary_list; call recordings_list; call providers_list; } |
  python3 -I -c 'import json,sys; h,w,m,p=[json.loads(l)["ok"] for l in sys.stdin]; print(h["total"], len(w), len(m), sum(x["has_key"] for x in p), sum(not x["preset"] for x in p))'; }
is history_words_meetings_keys_services_are_gone "$(counts)" "0 0 0 0 0"
is the_permission_to_paste_is_gone "$(pasting) $(token)" "Missing "
is settings_are_as_on_the_first_start "$(call get_settings)" "$FRESH"
rest() { (cd "$D" && find . \( -path ./e2e -o -path ./webview -o -path ./models \) -prune -o ! -type d -print | grep -vxE './voiceflow\.db(-wal|-shm)?|./logs/(voiceflow|speech)\.log' | sort | tr '\n' ' '); }
is no_file_is_left "$(rest)" ""
left=$(grep -rlaE "$MARK|$KEY|fellow" "$D" --exclude-dir=e2e --exclude-dir=models | head -3)
is no_word_is_left_in_any_file "$left" ""
is speech_models_stay "$(find "$D/models" -name '*.gguf' | wc -l)" 2
call crashed_before | grep -q true && fail "the_crash_is_forgotten" || pass "the_crash_is_forgotten"
stop erased

# With the speech models too, on stand-ins: the real ones are links to files this run does not own.
rm -f "$D/models"/*.gguf; echo model >"$D/models/cohere-transcribe-2.0-nano-Q4_K_M.gguf"; ln -s "$work/outside/mine.wav" "$D/models/link.gguf"
VF_AGENT_MODELS=0 start none
call reset_all '{"confirm":"RESET","models":true}' >/dev/null
is speech_models_go_when_asked "$(find "$D/models" ! -type d 2>/dev/null | wc -l) $(cat "$work/outside/mine.wav")" "0 mine"
stop models
exit "$bad"
