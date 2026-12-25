# Dictation

The user holds the hotkey (or runs `voiceflow ptt start` from a compositor bind), speaks, releases; VoiceFlow transcribes and delivers the text at the cursor, then saves a history row with timings. Headless, the WAV replaces the mic and the file sink replaces the paste.

## Sub-features

- `dict-hold` start and stop a session from the CLI path a compositor bind uses.
- `dict-words` the last words in the pill while the user talks, which change nothing about the text.
- `dict-deliver` the final text reaches the window that was in front at release, once, with the configured spacing, or the row and the pill say that it did not.
- `dict-row` one `dictations` row with `audio_ms`, `t_stt_ms`, `t_tail_ms`, `t_rules_ms`, `t_paste_ms` and a truthful `delivery`.
- `dict-cancel` cancelling mid-hold delivers nothing; the row and its audio stay for a day.
- `dict-lost` a take that failed, was empty, or was cut off by a crash is in history with its audio, and can be tried again.

## How to get to it (user POV)

- Hold the hold chord (default from settings, e.g. a key chord bound via the compositor).
- Run `voiceflow ptt start` / `voiceflow ptt stop` (or `toggle`) from a compositor bind.
- The Dictation page shows the result at the top. (Not reachable headless. In a browser on the mock: `VITE_MOCK=1 pnpm -C app dev`, then `/?history=long`, `failed` or `empty`.)

## Driving it with vf-agent

Preconditions:

- Baseline from `README.md`, history empty (fresh instance).
- `EV=/tmp/voiceflow-verify/$(date +%Y%m%d-%H%M%S)-dictation; mkdir -p $EV`.

- **Start the hold.** Take a mark and start from the clip. Run `M=$(scripts/vf-agent mark); scripts/vf-agent ptt start --audio-file $VF_AGENT_JFK`. Exit 0; `scripts/vf-agent wait PhaseEvent --contains Recording --since $M --timeout 10` prints a `{"Recording":{"mode":"Toggle",…}}` line.
- **Speak.** Let the clip play to its end. Run `scripts/vf-agent wait AudioFileEnd --contains Dictation --since $M --timeout 30`. Before it returns, `WordsEvent` lines bring the sentence bit by bit, the first within about 2 s (`grep WordsEvent $VF_AGENT_DATA/e2e/events.jsonl`). None comes with `ui.live_words` or `ui.overlay` off, or on a computer where two looks in a row took over 300 ms: `grep "looks for the pill" $VF_AGENT_DATA/logs/speech.log`. `scripts/speech-latency.py <label> 10 words` compares the release to text with and without them.
- **Release.** Run `scripts/vf-agent ptt stop` then `scripts/vf-agent wait PhaseEvent --contains '"Idle"' --since $M --timeout 60`. Between them the log shows `Transcribing`, `Delivering`, `DeliveredEvent` with `{"Pasted":{"method":"FileSink"}}`.
- **Delivered text.** Run `cat $VF_AGENT_DATA/e2e/delivered.txt | tee $EV/delivered.txt`. Normalised, it equals the expected JFK sentence, exactly once.
- **History row.** Run `scripts/vf-agent call history_list '{"query":{"search":null,"offset":0,"limit":0}}' | tee $EV/history.json`. `total` is 1; the item has `stt_model` `cohere-2-nano-q4`, `audio_ms` a little over 11000 (the clip, then silence until the stop), `outcome` `"Delivered"`, `has_audio` true, integer `t_tail_ms` (0 is valid), integer `t_paste_ms`, `delivery` `{"Pasted":{"method":"FileSink"}}`, `raw` = `pasted`.
- **Hotkey.** `call hotkey '{"action":"hold","down":true,"audio":"<wav>"}'` presses the dictation key and `"down":false` lets go. Under 500 ms latches the take, longer is hold-to-talk, and a second press ends either. `"heard":false` moves the key without telling the app, like a compositor that drops a release. The sink must hold the text with no escape code (`grep -c $'\x1b' delivered.txt` prints 0).
- **Cancel.** Start another hold and cancel it. Run `M=$(scripts/vf-agent mark); scripts/vf-agent ptt start --audio-file $VF_AGENT_JFK; scripts/vf-agent wait PhaseEvent --contains Recording --since $M; scripts/vf-agent ptt cancel; scripts/vf-agent wait PhaseEvent --contains '"Idle"' --since $M`. `delivered.txt` is unchanged and `history_list` has a new row with `outcome` `"Cancelled"`, empty `pasted` and `has_audio` true. Cancel within 300 ms of the start leaves no row.
- **Not delivered.** `call desktop` (see SKILL.md) moves the focus, hangs the window or copies something else. The row's `delivery` is then `{"NotPasted":{"reason","press","rest"}}`, `call desktop '{}'` shows the text on the clipboard, and the pill is `Copied` with `failed` true, or `Rest` when only the first part landed.
- **Long text.** With a terminal in front (`"app":"foot"`) more than 700 characters arrive in parts: `history_edit` the newest row to a long text, `call paste_last`, and read the sizes in `pastes`.
- **Try again.** Run `scripts/vf-agent call history_retranscribe '{"id":<id>,"model":null}'` on that row. It returns the text, and the row now holds it with `outcome` `{"Kept":{"why":"Retry"}}`. Nothing reaches the sink. A row that already has text is not changed.
- **Microphone.** `call fake_mic '{"path":"<wav>","delay_ms":300}'` plugs in a microphone that plays the file from the moment it opens; `{"path":null}` pulls it out. A `ptt start` without `--audio-file` records it. `call mic_state` says whether it is open and what is proven: `clean` takes in a row and the last `opened_in` times.
- **Pauses.** A take longer than 28 s with gaps of a second has `pauses` in its row: `word` counts words of `raw`, `at_ms` is where the voice comes back. A shorter one may be decoded in one piece and have none. `SELECT length(levels) FROM dictations` is 256.
- **Missed speech.** `scripts/vf-agent call deafen '{"decodes":1}'` makes the next transcript come back empty. The next take of the clip ends as `{"Empty":{"why":"MissedSpeech"}}`.
- **Drowned words.** Two short words with 1 to 3 s of quiet around each make the model answer nothing. The worker then decodes each part alone: `grep "second look" $VF_AGENT_DATA/logs/speech.log` has the number of characters, parts and ms, never the words. `takes.drowned_words_are_found` in agent-e2e makes such a take from the JFK clip.
- **Speech worker.** `call stt_worker` gives its `pid` and `restarts`. `kill -9` or `kill -STOP` that PID during a take: the text still arrives, once, `restarts` is one more and the old PID is gone. `call unload_after_ms '{"ms":1500}'` makes it leave while idle, and the next take starts it. `scripts/speech-latency.py <label>` measures takes idle and beside a long transcript, with the memory.
- **File names.** `text.file_names` is on by default. Put a terminal in front whose process has a shell in a git project (`desktop` with `"app":"foot","pid":<pid>`), and run `scripts/vf-agent call hear '{"text":"Open settings fields dot ts."}'` before the take: the next transcript is that text, whatever the clip says. The sink and the row's `pasted` have the project's spelling, `raw` has the words as said. `names.*` in agent-e2e does this.
- **Crash.** Start a take, wait 8 s, `kill -9` the `app=` PID in `$VF_AGENT_DATA/e2e/pids`, then `scripts/vf-agent stop` and `scripts/vf-agent start $VF_AGENT_DATA`. `scripts/vf-agent wait TakeEvent --contains Restart --since <mark before the start> --timeout 90` prints a line, and the row has the text of those 8 s.
- **Proof.** Run `scripts/vf-agent collect $EV`. The directory holds the events, the sink, the history JSON and `app.log` with `dictation 1 saved: audio_ms=… t_paste_ms=…`.

- **Pill.** `call pill_state` during a take answers `{"Recording":{"elapsed_ms":…}}`. After it, `grep PillEvent $VF_AGENT_DATA/e2e/events.jsonl` shows `Recording`, `Writing`, `Sent`, `Hidden`. Its pictures: `scripts/pill-check.mjs --shots <dir>`. A film of the live words: `scripts/pill-film.mjs <dir>`.

## Gotchas

- Take the mark before `ptt start`; `wait` without `--since` matches the previous session's `Idle`.
- `TakeEvent` is the end of a take and comes with its `outcome`; `Idle` only says that no take is left. With two takes in flight, wait for the `TakeEvent`s.
- Talk key ids are `hold` and `hold-language`; `call hotkey` answers `bad_args` for anything else, so do not throw its reply away.
- `ptt stop` before `AudioFileEnd` truncates the audio: the transcript is a prefix, not a failure of STT.
- `ptt stop` and `ptt toggle` come from a key the app cannot see, so the paste waits until 150 ms after the command; `t_paste_ms` is what was left of that when the text was ready.
- Default settings set `output.append_space`/`prepend_space` off; if a recipe turns them on, the sink gets the extra spaces too.
- The global hotkey backends, the overlay and real paste injectors are not reachable headless. Report them NOT VERIFIED and add the check to `docs/v2/LAPTOP-CHECKS.md`.
- `ptt start --audio-file` exists only in `e2e` builds; a release binary rejects it with exit 2.
