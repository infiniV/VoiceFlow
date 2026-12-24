# Meeting Mode

The user records a meeting from a mic and the system audio (loopback); VoiceFlow writes a stereo 16 kHz WAV (L = mic = Me, R = loopback = Them), transcribes it on demand in the background, labels segments by channel, and exports TXT/MD/SRT/JSON. Headless, both sources are WAV files played in real time.

## Sub-features

- `meet-start` start with a mic and a loopback source; a recording row appears in `Recording` state.
- `meet-pause` pause and resume; paused time is excluded from the duration.
- `meet-stop` stop finalises a stereo WAV (one source → mono) and marks the row `Finished`.
- `meet-transcribe` background transcription with `JobEvent` progress to `Done`.
- `meet-speakers` loopback speech is labelled `Them`, mic speech `Me`.
- `meet-export` export writes a file under `DATA/exports/`.
- `meet-write-error` a full disk or a deleted folder stops the recording within a second; the row says `OutOfSpace` or `WriteFailed` and keeps what was recorded.
- `meet-crash` a transcript the app was killed on starts again by itself once, and after a second kill says it failed.
- `meet-list` `recordings_list` / `recording_get` / `recording_update` / `recording_delete`.

## How to get to it (user POV)

- Meetings → Record a meeting → pick the two sources → Start recording / Pause / Stop and write it down. (Not reachable headless; same commands: `meeting_start`, `meeting_pause`, `meeting_resume`, `meeting_stop`.)
- One meeting → Write it down, Export. (Same commands: `recording_transcribe`, `recording_export`.)

## Driving it with vf-agent

Preconditions:

- Baseline from `README.md`.
- A 1 s silent mic file: `python3 -I -c "import wave,sys; w=wave.open(sys.argv[1],'wb'); w.setnchannels(1); w.setsampwidth(2); w.setframerate(16000); w.writeframes(b'\0\0'*16000); w.close()" $VF_AGENT_DATA/silence.wav`.
- Explicit transcription only: `scripts/vf-agent call get_settings`, set `meetings.auto_transcribe` to `false`, send it back with `scripts/vf-agent call set_settings '{"settings":<edited>}'`.
- `EV=/tmp/voiceflow-verify/$(date +%Y%m%d-%H%M%S)-meeting; mkdir -p $EV`.

- **Start.** Pick the silent mic and JFK as system audio. Run `M=$(scripts/vf-agent mark); scripts/vf-agent call meeting_start "{\"mic\":\"file:$VF_AGENT_DATA/silence.wav\",\"loopback\":\"file:/data/voiceflow-v2/spikes/models/jfk.wav\"}"`. Reply `{"ok":<id>}`; `MeetingEvent` lines start at 10 Hz with `"state":"Recording"`.
- **Pause and resume (optional).** Run `scripts/vf-agent call meeting_pause`, then `scripts/vf-agent call meeting_resume`. `MeetingEvent` shows `"Paused"` then `"Recording"`, and `elapsed_ms` does not advance while paused.
- **Let the call play.** Run `scripts/vf-agent wait AudioFileEnd --contains Loopback --since $M --timeout 30`, then `sleep 0.5` (the recorder commits 200 ms behind its clock).
- **Stop.** Run `scripts/vf-agent call meeting_stop | tee $EV/stop.json`. `channels` 2, `sources` `["Mic","Loopback"]`, `state` `Finished`, `duration_ms` ≈ 11800. Check the file: `python3 -I -c "import wave,sys; w=wave.open(sys.argv[1]); print(w.getnchannels(), w.getframerate(), w.getnframes()*1000//w.getframerate())" <audio_path>` prints `2 16000 <ms>`.
- **Transcribe.** Run `M=$(scripts/vf-agent mark); scripts/vf-agent call recording_transcribe '{"id":<id>,"model":null}'` then `scripts/vf-agent wait JobEvent --contains Transcribe --contains '"Done"' --since $M --timeout 180`.
- **Me/Them.** Run `scripts/vf-agent call recording_get '{"id":<id>}' | tee $EV/recording.json`. `recording.transcript` is `"Done"`; the segments with `speaker` `Them` join to the JFK sentence (normalised similarity ≥ 0.9); no `Me` segment has words (the mic was silent).
- **Export.** Run `scripts/vf-agent call recording_export '{"id":<id>,"format":"Txt"}'` (also `Md`, `Srt`, `Json`). The reply is a path under `$VF_AGENT_DATA/exports/`; the file contains the sentence. Copy it into `$EV`.
- **Deleted folder.** Start again, `sleep 3`, `rm -rf $VF_AGENT_DATA/recordings`. Within a second a `MeetingEvent` says `WriteFailed`, and `recording_get` has a `duration_ms` that matches the file, which is back.
- **Full disk.** See `step5.full_disk` in `scripts/agent-e2e.sh`: `prlimit --fsize=<bytes>:` on the app limits how large its files get. The app must be started from a shell with `trap '' XFSZ`, or the kernel kills it instead of failing the write.
- **Killed while writing.** `recording_transcribe`, wait for `Running`, `kill -9` the `app=` pid in `e2e/pids`, `stop`, `start $VF_AGENT_DATA`. The job runs again. Do it twice in a row and `transcript` is `Failed`.
- **Proof.** Run `scripts/vf-agent collect $EV`.

## Gotchas

- With `meetings.auto_transcribe` on (the default), `meeting_stop` already queues a transcription; a `recording_transcribe` while that job is queued or running is a no-op (fixed; `step4.one_transcribe_job`). One sent after the auto job finished starts a new job.
- Device keys must be `file:` + an absolute path. Real device keys from `meeting_sources` open the operator's mic and system audio: never use them headless.
- A file source keeps sending silence after its end until `meeting_stop`; duration is wall-clock, not file length.
- One source gives a mono WAV and every segment is labelled by that source (`Me` for mic only, `Them` for loopback only).
- `recording_summarize` needs an LLM provider (network, keys): NOT VERIFIED headless unless a local mock provider is configured.
- Long recordings: `read_wav` loads the whole file into the meeting worker (~2 GB peak for 2 hours). Don't feed hour-long files in a routine run.
