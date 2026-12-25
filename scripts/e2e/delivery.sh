# shellcheck shell=bash
# Delivery tells the truth. The desktop is in memory (vf-output's desk.rs) and the pipeline is the real one.
# The app finds this git first. It is the real one, and hangs while the file `slow` is there.
mkdir -p "$RES/bin"
cat >"$RES/bin/git" <<EOF
#!/bin/sh
[ -e "$RES/bin/slow" ] && { touch "$RES/bin/hung"; exec sleep 5; }
exec "$(command -v git)" "\$@"
EOF
chmod +x "$RES/bin/git"
PATH="$RES/bin:$PATH" open_app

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

closing_checks
