# VoiceFlow verification map

This directory is the maintained source for verifying the user-facing behaviour of VoiceFlow v2. Read the index before driving the app, then use the matching feature file as the recipe. The harness is `scripts/vf-agent` (see `../SKILL.md`).

## Baseline preconditions

- A headless instance started by this run: `scripts/vf-agent start`, with `VF_AGENT_DATA` set to the printed `DATA=` dir (a fresh `/tmp/vf-agent.XXXXXX`).
- `scripts/vf-agent doctor` exits 0.
- `DATA/models/` holds `cohere-transcribe-2.0-nano-Q4_K_M.gguf` and `silero-vad-v6.2-F32.gguf` (symlinked by `start`).
- The model is loaded: `scripts/vf-agent call select_model '{"id":"cohere-2-nano-q4"}'` returned `{"ok":null}`.
- Test clip `/data/voiceflow-v2/spikes/models/jfk.wav`; expected text, normalised (lowercase, punctuation stripped): `and so my fellow americans ask not what your country can do for you ask what you can do for your country`.
- Never drive an instance this run did not start.

## Driving conventions

- Start every recipe from the baseline unless its preconditions say otherwise; a recipe that needs an empty history starts its own instance.
- Before every action whose result arrives as an event, take `M=$(scripts/vf-agent mark)` and wait with `--since $M`. No fixed sleeps for state.
- Treat every command as literal. JSON argument names are the tauri-specta ones in `app/src/lib/bindings.ts`.
- Audio comes only from files: `ptt start --audio-file <wav>` for dictation, `file:<abs path>` device keys for meetings.
- Restore nothing by hand: each run uses its own throwaway data dir. Do not remove proof artifacts during cleanup.

## Proof and skip reporting

- Capture the user action and the resulting state: the command, its reply, the events between the mark and the terminal event, and a second read of the stored result.
- Store proof under `/tmp/voiceflow-verify/<run>/`; finish with `scripts/vf-agent collect /tmp/voiceflow-verify/<run>`.
- CLI proof includes the command, stdout, stderr and exit code.
- Mutation proof includes a read-only second view (`history_list`, `dictionary_list`, `recording_get`, the file on disk).
- Record the feature ID and entry point used with every artifact.
- Report an unreachable path with the attempted command and the unmet precondition. A hotkey hold, the tray menu and dashboard buttons are not reachable headless: report them as NOT VERIFIED, never as verified through `ptt` or `call`.

## Feature entry contract

Each feature file starts with an H1 title and one paragraph describing the user-visible behaviour, then exactly four H2 sections in this order:

1. `Sub-features` lists short IDs with one line for each behaviour.
2. `How to get to it (user POV)` lists every user entry point.
3. `Driving it with vf-agent` starts with `Preconditions:` and uses labelled bullets that pair each user action with an exact command and observable result.
4. `Gotchas` lists traps that can waste or invalidate a run.

## Features

- [Dictation](./dictation.md) covers hold-to-talk from a file into the sink, partials, the dictation row and its timings, cancel.
- [Learning loop](./learning-loop.md) covers a history edit that teaches a rule and the next dictation that applies it.
- [Meeting Mode](./meeting-mode.md) covers recording mic + loopback from files, pause/resume, stereo WAV, transcription with Me/Them, export.
- [File transcription CLI](./transcribe-cli.md) covers `voiceflow transcribe <file>` in every format, without an instance.
- [Privacy](./privacy.md) covers staying offline, where a text went, the problem report, the crash notice and "Erase everything".
- [Updates](./updates.md) covers who gets a release, what is refused, waiting while somebody talks, and an AppImage that replaces itself.
- [Model management](./model-management.md) covers the catalog, selecting a model, importing a custom GGUF and deleting it.
