# Dictation

The user holds the hotkey (or runs `voiceflow ptt start` from a compositor bind), speaks, releases; VoiceFlow transcribes and delivers the text at the cursor, then saves a history row with timings. Headless, the WAV replaces the mic and the file sink replaces the paste.

## Sub-features

- `dict-hold` start and stop a session from the CLI path a compositor bind uses.
- `dict-partials` live partial text per finished VAD segment.
- `dict-deliver` the final text reaches the target once, with the configured spacing.
- `dict-row` one `dictations` row with `audio_ms`, `t_stt_ms`, `t_tail_ms`, `t_rules_ms`, `t_paste_ms` and a truthful `delivery`.
- `dict-cancel` cancelling mid-hold delivers nothing and saves no row.

## How to get to it (user POV)

- Hold the hold chord (default from settings, e.g. a key chord bound via the compositor).
- Run `voiceflow ptt start` / `voiceflow ptt stop` (or `toggle`) from a compositor bind.
- The dashboard's Home page shows the result in History. (Not reachable headless.)

## Driving it with vf-agent

Preconditions:

- Baseline from `README.md`, history empty (fresh instance).
- `EV=/tmp/voiceflow-verify/$(date +%Y%m%d-%H%M%S)-dictation; mkdir -p $EV`.

- **Start the hold.** Take a mark and start from the clip. Run `M=$(scripts/vf-agent mark); scripts/vf-agent ptt start --audio-file /data/voiceflow-v2/spikes/models/jfk.wav`. Exit 0; `scripts/vf-agent wait PhaseEvent --contains Recording --since $M --timeout 10` prints a `{"Recording":{"mode":"Toggle",…}}` line.
- **Speak.** Let the clip play to its end. Run `scripts/vf-agent wait AudioFileEnd --contains Dictation --since $M --timeout 30`. Before it returns, `PartialEvent` lines grow to the full sentence (`grep PartialEvent $VF_AGENT_DATA/e2e/events.jsonl`).
- **Release.** Run `scripts/vf-agent ptt stop` then `scripts/vf-agent wait PhaseEvent --contains '"Idle"' --since $M --timeout 60`. Between them the log shows `Transcribing`, `Delivering`, `DeliveredEvent` with `{"Pasted":{"method":"FileSink"}}`.
- **Delivered text.** Run `cat $VF_AGENT_DATA/e2e/delivered.txt | tee $EV/delivered.txt`. Normalised, it equals the expected JFK sentence, exactly once.
- **History row.** Run `scripts/vf-agent call history_list '{"query":{"search":null,"offset":0,"limit":0}}' | tee $EV/history.json`. `total` is 1; the item has `stt_model` `cohere-2-nano-q4`, `audio_ms` 11000, integer `t_tail_ms` (0 is valid), integer `t_paste_ms`, `delivery` `{"Pasted":{"method":"FileSink"}}`, `raw` = `pasted`.
- **Hotkey.** `call hotkey '{"action":"hold","down":true,"audio":"<wav>"}'` presses the dictation key and `"down":false` lets go. Under 500 ms latches the take, longer is hold-to-talk, and a second press ends either. `"heard":false` moves the key without telling the app, like a compositor that drops a release. The sink must hold the text with no escape code (`grep -c $'\x1b' delivered.txt` prints 0).
- **Cancel.** Start another hold and cancel it. Run `M=$(scripts/vf-agent mark); scripts/vf-agent ptt start --audio-file /data/voiceflow-v2/spikes/models/jfk.wav; scripts/vf-agent wait PhaseEvent --contains Recording --since $M; scripts/vf-agent ptt cancel; scripts/vf-agent wait PhaseEvent --contains '"Idle"' --since $M`. `delivered.txt` is unchanged and `history_list` still has `total` 1.
- **Proof.** Run `scripts/vf-agent collect $EV`. The directory holds the events, the sink, the history JSON and `app.log` with `dictation 1 saved: audio_ms=… t_paste_ms=…`.

## Gotchas

- Take the mark before `ptt start`; `wait` without `--since` matches the previous session's `Idle`.
- `ptt stop` before `AudioFileEnd` truncates the audio: the transcript is a prefix, not a failure of STT.
- `ptt stop` and `ptt toggle` come from a key the app cannot see, so the paste waits until 150 ms after the command; `t_paste_ms` is what was left of that when the text was ready.
- Default settings set `output.append_space`/`prepend_space` off; if a recipe turns them on, the sink gets the extra spaces too.
- The global hotkey backends, the overlay and real paste injectors are not reachable headless. Report them NOT VERIFIED; `scripts/e2e-linux.sh` is the desktop-only path and needs the operator's explicit go.
- `ptt start --audio-file` exists only in `e2e` builds; a release binary rejects it with exit 2.
