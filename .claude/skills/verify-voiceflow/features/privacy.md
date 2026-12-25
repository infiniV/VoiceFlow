# Privacy

"Stay offline" in Settings stops every connection VoiceFlow makes. Each dictation says whether its text stayed on this machine or which service got it. "Save a report" on This computer shows a problem report and saves it to a file; after a crash the next start offers it. "Erase everything" deletes all VoiceFlow keeps, with or without the speech models.

## Sub-features

- `offline-switch` with `general.offline` on, no request leaves the app and the commands that need one fail with code `offline`.
- `sent-to` `sent_to` of a dictation row is `"Nobody"`, `{"Service": name}` or, for rows from before schema 6, `"Unknown"`.
- `report` `report_text` returns the report, `report_save` writes exactly that text, and neither has a word the user said.
- `crash-notice` `crashed_before` is true in the run after a crash.
- `erase` `reset_all` empties the data folder and the key store and names what it could not erase.

## How to get to it (user POV)

- Settings, VoiceFlow, "Stay offline". What it stops says so next to its button: Speech model, Rewrite with AI, Summarize in a meeting, the download strip of setup.
- Dictation page: the line under the latest one; in the list, next to the actions of a row that has the pointer or the keyboard.
- Settings, Rarely needed, This computer, "Save a report…". After a crash a notice has "See the report".
- Settings, Rarely needed, "Erase everything".

## Driving it with vf-agent

Preconditions:

- Baseline from `README.md`, and `strace` on PATH for the count of connections.

- **All of it.** Run `scripts/e2e-privacy.sh /tmp/voiceflow-verify/privacy`. Every line starts with `PASS privacy.`; the folder has the report, the trace and the logs of the app.
- **Switch.** Set `general.offline` with `set_settings`, then run `scripts/vf-agent call provider_test '{"id":"groq"}'`. Exit 1 with code `offline`.
- **Report.** Run `scripts/vf-agent call report_text`, then `scripts/vf-agent call report_save '{"path":"/tmp/voiceflow-verify/report.txt"}'`. The file has the same text.
- **Crash.** Run `scripts/vf-agent call panic '{"text":"hello"}'`, stop, start on the same folder. `crashed_before` says true, and the report names `faults.rs` and not `hello`.
- **Erase.** Run `scripts/vf-agent call reset_all '{"confirm":"RESET","models":false}'`. Reply `{"ok":{"left":[]}}`; `history_list` is empty; `find $VF_AGENT_DATA -type f` has the database, the log, `models/` and `e2e/`.

## Gotchas

- `reset_all` runs only on a folder this run made. With `"models":true` it deletes the links `start` made, not the files they lead to, and names them in `left`.
- "Stay offline" blocks `127.0.0.1` too: a server on this machine may send the text on. A local Ollama does not work with it on.
- The dashboard's buttons and the save dialog are not reachable headless: vitest covers them, the real ones are in `LAPTOP-CHECKS.md` (U18).
