# shellcheck shell=bash
# Takes that are lost in every way, and what history and the pill say about each.
open_app

NOISE=$VF_AGENT_DATA/noise.wav
python3 -I -c "
import array,random,sys,wave
random.seed(7); w=wave.open(sys.argv[1],'wb'); w.setnchannels(1); w.setsampwidth(2); w.setframerate(16000)
w.writeframes(array.array('h', (random.randint(-500,500) for _ in range(16000*9))).tobytes()); w.close()" "$NOISE"
pm=$("$A" mark); n=$(sink_size); row_is takes.noise_leaves_a_row_with_audio "$(take "$NOISE" stop)" '"Empty"' 9000 "$n"
pill_says pill.nothing_heard "$pm" "Recording Writing NothingHeard"

pm=$("$A" mark); row_is takes.dead_microphone "$(take "$SILENCE" stop)" DeadMic 1000 "$n"
pill_says pill.silent_microphone "$pm" "Recording Writing Silent"
# On half a second of nothing the model alone writes "Okay." or "Yeah.".
TAP=$VF_AGENT_DATA/tap.wav
python3 -I -c "
import wave,sys; w=wave.open(sys.argv[1],'wb'); w.setnchannels(1); w.setsampwidth(2); w.setframerate(16000)
w.writeframes(b'\0\0'*8000); w.close()" "$TAP"
row_is takes.empty_tap_pastes_nothing "$(take "$TAP" stop)" DeadMic 500 "$n"

quiet=$(take "$QUIET" stop)
row_is takes.quiet_take_is_delivered "$quiet" Delivered 3300
[[ $(field "$quiet" pasted) == *"fellow Ameri"[ck]ans* ]] && pred PASS takes.quiet_take_has_its_words "$(field "$quiet" pasted)" ||
  pred FAIL takes.quiet_take_has_its_words "$(field "$quiet" pasted)"

sleep 1 # the card of the take before is gone, else the key press takes it away first
pm=$("$A" mark); "$A" ptt start >/dev/null
pill_says pill.no_microphone "$pm" "NoMic"

# Our own start sound, as loud as the file is, is not a word.
n=$(sink_size)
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

closing_checks
