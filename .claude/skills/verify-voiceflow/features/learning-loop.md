# Learning loop

When the user corrects a dictation on the Dictation page (or with Fix last), VoiceFlow aligns the edit against what it delivered and suggests a replacement (`heard → term`). Nothing changes until the user says yes; from then on it applies to every later dictation. A no is remembered for that pair.

## Sub-features

- `learn-edit` a history edit returns the suggestions it makes, and no rule becomes active.
- `learn-answer` `suggestion_answer` with `yes: true` stores the word as `Active`; `yes: false` stores it as `Rejected` and the pair is not suggested again.
- `learn-remove` taking a heard form off a word (`dictionary_upsert`) removes its rule.
- `learn-snippet` a snippet from an older version (`kind` `Snippet`) writes its longer text when its name is said.
- `learn-apply` the next dictation of the same audio delivers the corrected term.
- `learn-fixlast` the fix-last path (`fix_last_apply`) suggests the same way.
- `learn-metrics` `learning_metrics` and `stats` reflect the correction.

## How to get to it (user POV)

- Dictation page → Fix on a row → edit → Save and copy. (Not reachable headless; same command: `history_edit`.)
- The fix-last hotkey or tray "Fix last dictation" → edit → apply. (Window not reachable headless; same command: `fix_last_apply`.)
- Answer in the toast after the edit, or later in Words, under Is this right?. (Same command: `suggestion_answer`.)

## Driving it with vf-agent

Preconditions:

- Baseline from `README.md` and one JFK dictation already delivered (run the `dictation.md` steps up to **History row**), so `history_list` has one item with id 1 and "Americans" in `pasted`.
- `EV=/tmp/voiceflow-verify/$(date +%Y%m%d-%H%M%S)-learning; mkdir -p $EV`.

- **Edit the row.** Replace "fellow Americans" with "phellow Amerikans" and save. Run `scripts/vf-agent call history_edit '{"id":1,"fin":"And so, my phellow Amerikans. Ask not! What your country can do for you. Ask what you can do for your country."}' | tee $EV/learned.json`. The reply's `ok` array holds a suggestion with an `id`, `heard` `fellow Americans`, `term` `phellow Amerikans`. `learning_metrics` says `active_rules` 0 and `candidates` 1, and `suggestions_list` returns the same suggestion.
- **Say yes.** Run `scripts/vf-agent call suggestion_answer '{"id":<id>,"yes":true}'`. The reply is the word with `heard_as` `["fellow Americans"]` and `status` `Active`; `events.jsonl` gains a `LearnedEvent`. Answering the same id again is an error.
- **Stored word.** Run `scripts/vf-agent call dictionary_list | tee $EV/dictionary.json`. The `phellow Amerikans` entry is present and `Active`.
- **Dictate again.** Repeat the dictation hold with the same clip (`dictation.md`, **Start the hold** → **Release**). The bytes appended to `delivered.txt` contain `phellow Amerikans` and not `fellow Americans`.
- **Second row.** Run `scripts/vf-agent call history_list '{"query":{"search":null,"offset":0,"limit":1}}'`. The newest item's `after_rules`/`pasted` contain `phellow Amerikans`; `raw` still says `fellow Americans` (the rule runs after STT).
- **Fix last.** Run `scripts/vf-agent call fix_last_apply '{"id":2,"fin":"<pasted with one more word changed>"}'`. The reply lists what it suggests; `history_list` shows `fin` set on row 2.
- **Metrics.** Run `scripts/vf-agent call learning_metrics` and `scripts/vf-agent call stats`. Edit counts are non-zero.
- **Proof.** Run `scripts/vf-agent collect $EV`.

## Gotchas

- `history_edit` takes the full corrected text as `fin`, not a diff. Build it from the row's `pasted` (agent-e2e does `pasted.replace("fellow Americans","phellow Amerikans")`).
- `fix_last_apply` also copies the text to the clipboard in a desktop build; headless the clipboard is the in-process sink clipboard, so the operator's clipboard is untouched.
- An edit that changes many words may suggest nothing (only small, sound-alike substitutions are suggested). That is expected behaviour, not a failure; use the one-word edit above as the proof.
- Everyday words are never suggested: "Americans" to "Amerikans" alone returns an empty array, because one everyday word is never the heard form and an everyday word is never the only new one (`crates/vf-text/src/everyday.rs`).
- Making the same correction again returns the same suggestion; repeating never activates it.
- The second dictation must use the same clip; a different recording may never produce "Americans".
