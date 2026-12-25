# shellcheck shell=bash
# The microphone path without a device: quiet for 3 s, then the clip.
open_app
MIC=$VF_AGENT_DATA/mic.wav
python3 -I -c "
import sys,wave
with wave.open(sys.argv[1]) as r: p, pcm = r.getparams(), r.readframes(r.getnframes())
with wave.open(sys.argv[2],'wb') as w: w.setparams(p); w.writeframes(b'\\0' * (p.framerate * 3 * p.sampwidth * p.nchannels) + pcm)" "$CLIP" "$MIC"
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

# Killed in the middle of a take.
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

closing_checks
