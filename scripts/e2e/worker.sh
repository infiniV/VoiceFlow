# shellcheck shell=bash
# One speech worker for everything. The transcript of a long file is under way while somebody dictates.
open_app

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
# A worker that ends twice at the same place of a transcript ends the transcript, and rightly so. These are to be two
# places: on a slow computer the second failure came before the transcript had moved.
progress() { python3 -I -c '
import json, sys
jobs = [e["payload"] for e in map(json.loads, open(sys.argv[1]).read().split("\n")[:-1]) if e["event"] == "JobEvent"]
print(max([j["state"]["Running"]["progress"] for j in jobs if j["kind"] == "Transcribe" and "Running" in j["state"]], default=0))' "$VF_AGENT_DATA/e2e/events.jsonl"; }
was=$(progress)
for _ in $(seq 240); do { [ "$(progress)" = "$was" ] && job_runs; } || break; sleep 0.25; done
job_runs || say "INFO the transcript was over before the worker was stopped"
worker_fails worker.stopped_during_a_take -STOP
for _ in $(seq 800); do job_runs || break; sleep 0.5; done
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

closing_checks
