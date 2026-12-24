# File transcription CLI

`voiceflow transcribe <file>` decodes any supported audio file (wav, mp3, ogg, flac, m4a), transcribes it with the selected or given model and prints TXT, SRT, MD or JSON. It needs no running instance, display, tray or D-Bus, and reads the settings database read-only.

## Sub-features

- `cli-txt` default plain-text output to stdout.
- `cli-formats` `--format srt|md|json` produce timed exports.
- `cli-out` `--out <path>` writes the file instead of stdout.
- `cli-model` `--model <id>` overrides the stored `stt.model`.
- `cli-missing` a model that is not on disk exits 3 with a message naming the models dir.
- `cli-errors` bad arguments exit 2 with usage; a missing file exits 1.

## How to get to it (user POV)

- Run `voiceflow transcribe <file> [--format txt|srt|md|json] [--model <id>] [--out <path>]` in a terminal.
- (The dashboard's import-a-file flow uses `recording_import` instead; see `meeting-mode.md`.)

## Driving it with vf-agent

Preconditions:

- A built binary (`scripts/vf-agent build` prints `BIN=`); release builds behave the same for this feature.
- A data dir with the models linked. Any vf-agent `DATA` works, running or stopped; or a bare one: `T=$(mktemp -d /tmp/vf-cli.XXXXXX); mkdir $T/models; ln -s /data/voiceflow-v2/spikes/models/cohere-nano-Q4_K_M.gguf $T/models/cohere-transcribe-2.0-nano-Q4_K_M.gguf; ln -s /data/voiceflow-v2/evidence/stt/models/silero-vad-v6.2-F32.gguf $T/models/`.
- `EV=/tmp/voiceflow-verify/$(date +%Y%m%d-%H%M%S)-transcribe-cli; mkdir -p $EV`.

- **Plain text.** Run `VOICEFLOW_DATA_DIR=$T $BIN transcribe /data/voiceflow-v2/spikes/models/jfk.wav --model cohere-2-nano-q4 >$EV/jfk.txt 2>$EV/jfk.err; echo $? >$EV/jfk.exit`. Exit 0; `jfk.txt` normalises to the JFK sentence; progress lines only in stderr.
- **SRT to a file.** Run `VOICEFLOW_DATA_DIR=$T $BIN transcribe /data/voiceflow-v2/spikes/models/jfk.wav --model cohere-2-nano-q4 --format srt --out $EV/jfk.srt`. Exit 0; `jfk.srt` starts with `1` and a `00:00:00,000 --> ` timing line.
- **JSON.** Same with `--format json --out $EV/jfk.json`. `python3 -m json.tool $EV/jfk.json` parses; segments carry `start_ms`/`end_ms`/`text`.
- **Missing model.** Run `VOICEFLOW_DATA_DIR=$T $BIN transcribe /data/voiceflow-v2/spikes/models/jfk.wav --model whisper-base-q8; echo $?`. Exit 3; stderr names the model and `$T/models`.
- **Bad arguments.** Run `$BIN transcribe jfk.wav --format docx; echo $?`. Exit 2 and the usage text.
- **Proof.** Keep the files in `$EV`; record each command and exit code in `$EV/commands.txt`.

## Gotchas

- Without `--model` the CLI uses the stored `stt.model` of `VOICEFLOW_DATA_DIR`; a fresh dir's default is `cohere-2-nano-q8`, which is not linked here, so it exits 3. Pass `--model cohere-2-nano-q4`.
- Without `VOICEFLOW_DATA_DIR` it reads the operator's real data dir: always set it.
- Opus files are not supported (no pure-Rust decoder); expect a decode error, not a crash.
- The CLI writes a temp WAV under `$TMPDIR` and removes it on exit; it never contacts a running instance.
