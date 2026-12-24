# Learning loop

When the user corrects a dictation in History (or with Fix last), VoiceFlow aligns the edit against what it delivered, learns a replacement rule (`heard_as → term`), and applies it to every later dictation.

## Sub-features

- `learn-edit` a history edit returns the dictionary entries it learned.
- `learn-active` the learned entry is stored with status `Active`.
- `learn-apply` the next dictation of the same audio delivers the corrected term.
- `learn-fixlast` the fix-last path (`fix_last_apply`) learns the same way.
- `learn-metrics` `learning_metrics` and `stats` reflect the correction.

## How to get to it (user POV)

- Dashboard → History → edit a row's text → save. (Not reachable headless; same command: `history_edit`.)
- The fix-last hotkey or tray "Fix last dictation" → edit → apply. (Window not reachable headless; same command: `fix_last_apply`.)

## Driving it with vf-agent

Preconditions:

- Baseline from `README.md` and one JFK dictation already delivered (run the `dictation.md` steps up to **History row**), so `history_list` has one item with id 1 and "Americans" in `pasted`.
- `EV=/tmp/voiceflow-verify/$(date +%Y%m%d-%H%M%S)-learning; mkdir -p $EV`.

- **Edit the row.** Replace "Americans" with "Amerikans" and save. Run `scripts/vf-agent call history_edit '{"id":1,"fin":"And so, my fellow Amerikans. Ask not! What your country can do for you. Ask what you can do for your country."}' | tee $EV/learned.json`. The reply's `ok` array holds an entry with `heard_as` `["Americans"]`, `term` `Amerikans`, `status` `Active`; `events.jsonl` gains a `LearnedEvent`.
- **Stored rule.** Run `scripts/vf-agent call dictionary_list | tee $EV/dictionary.json`. The `Amerikans` entry is present and `Active`.
- **Dictate again.** Repeat the dictation hold with the same clip (`dictation.md`, **Start the hold** → **Release**). The bytes appended to `delivered.txt` contain `Amerikans` and not `Americans`.
- **Second row.** Run `scripts/vf-agent call history_list '{"query":{"search":null,"offset":0,"limit":1}}'`. The newest item's `after_rules`/`pasted` contain `Amerikans`; `raw` still says `Americans` (the rule runs after STT).
- **Fix last.** Run `scripts/vf-agent call fix_last_apply '{"id":2,"fin":"<pasted with one more word changed>"}'`. The reply lists what it learned; `history_list` shows `fin` set on row 2.
- **Metrics.** Run `scripts/vf-agent call learning_metrics` and `scripts/vf-agent call stats`. Edit counts are non-zero.
- **Proof.** Run `scripts/vf-agent collect $EV`.

## Gotchas

- `history_edit` takes the full corrected text as `fin`, not a diff. Build it from the row's `pasted` (agent-e2e does `pasted.replace("Americans","Amerikans")`).
- `fix_last_apply` also copies the text to the clipboard in a desktop build; headless the clipboard is the in-process sink clipboard, so the operator's clipboard is untouched.
- An edit that changes many words may learn nothing (the aligner only promotes small, confident substitutions). That is expected behaviour, not a failure; use the one-word edit above as the proof.
- The second dictation must use the same clip; a different recording may never produce "Americans".
