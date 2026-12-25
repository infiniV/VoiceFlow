# shellcheck shell=bash
open_app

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

closing_checks
