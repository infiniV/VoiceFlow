---
name: verify-voiceflow
description: Drive VoiceFlow v2 (Tauri 2 + Rust desktop voice-to-text app, `app/src-tauri` + `crates/vf-*`) end to end with nothing on the operator's screen or speakers. Launches a headless `e2e` build on a private broadway display and D-Bus session, drives dictation, the learning loop, Meeting Mode, `voiceflow transcribe` and model management through `scripts/vf-agent` (control socket + events log + file output sink + file-backed audio), and captures evidence. Use it whenever you need to prove app behaviour beyond unit tests, before claiming a runtime fix works, or when `scripts/agent-e2e.sh` fails.
---

# Verify VoiceFlow

VoiceFlow is a tray app: hold a hotkey, speak, release, the transcript is pasted at the cursor; Meeting Mode records mic + system audio and transcribes it. On a real desktop that means windows, focus, keystrokes, clipboard and sound. Agents never use that path. Every recipe here runs the `e2e` cargo feature with `--headless` inside a sandbox the operator cannot see.

**The operator's rule: nothing appears on screen or comes out of the speakers.** No visible window, tray icon, focus or cursor change, keystrokes into real windows, `pw-play`, or reads of the operator's clipboard. Never kill processes by name; kill only PIDs you started. Never touch `~/.VoiceFlow`, `~/.local/share/VoiceFlow`, `~/.local/share/VoiceFlow-dev`, the real keyring or the default data dir.

**The maintenance rule: every new bug or mistake you hit while verifying adds a check here** — a predicate in `scripts/agent-e2e.sh`, a `doctor` line in `scripts/vf-agent`, a feature `Gotchas` bullet, or a row in [Known failure modes](#known-failure-modes). Do it in the same change as the fix.

Surfaces, in order of use: the headless app instance (primary), the `voiceflow transcribe` CLI (no instance), unit tests (`scripts/check.sh`). The React dashboard (`app/src/`) is not driven here: no recipe opens a webview.

## Launch

Tools and system packages: `CONTRIBUTING.md`.

```bash
cd <repo or worktree>
scripts/ci/fetch-test-models.sh        # once per computer: the models and the test clip, 340 MB into ~/.cache/voiceflow-test-models
export VF_AGENT_JFK=~/.cache/voiceflow-test-models/jfk.wav   # the clip in every recipe below
scripts/vf-agent build                 # builds the app with the e2e feature (dev profile), prints BIN=
scripts/vf-agent start                 # prints DATA=/tmp/vf-agent.XXXXXX and the ready line
export VF_AGENT_DATA=/tmp/vf-agent.XXXXXX   # the DATA= value; every later command reads it
```

`start` does, in order: makes a fresh data dir (or uses the one you pass, refusing the real ones), symlinks the speech model and VAD into `DATA/models/` under their catalog file names, starts `broadwayd` on a free private display (HTTP on a unix socket, no TCP port, nothing rendered anywhere), then runs `dbus-run-session -- voiceflow --headless` with `WAYLAND_DISPLAY`/`DISPLAY`/`HYPRLAND_INSTANCE_SIGNATURE` unset, `GDK_BACKEND=broadway`, `VOICEFLOW_DATA_DIR=DATA`.

Ready means the log line `headless-ready t_ms=<n> pid=<pid> data=<DATA>` in `DATA/e2e/app.log` **and** `DATA/e2e/instance.json` written (the control socket is up). `start` waits for both (30 s) and exits 1 with the log tail otherwise. A fresh data dir migrates the SQLite schema on first start; no seed data is needed. The model is not loaded until you select it:

```bash
scripts/vf-agent call select_model '{"id":"cohere-2-nano-q4"}'   # returns {"ok":null} once loaded (~0.1-1 s)
```

The files, if they lie elsewhere: `VF_AGENT_SPEECH_MODEL` (`cohere-transcribe-2.0-nano-Q4_K_M.gguf`, catalog `cohere-2-nano-q4`), `VF_AGENT_VAD_MODEL` (`silero-vad-v6.2-F32.gguf`) and `VF_AGENT_JFK`. `start` refuses when a model is missing. The clip is `jfk.wav` (11 s, "And so, my fellow Americans…").

What headless switches off (all in `app/src-tauri`, `core::headless()`): tray, dashboard and overlay windows, fix-last window, hotkey backends, `.desktop` file write, autostart, mic stream, sound cues (on by default in settings!), focused-app reads, v1 import from `~/.VoiceFlow`. Output goes through the real delivery pipeline to a desktop in memory (`vf_output::desk`): windows, a focus, a clipboard. The window `main` writes what it reads to `DATA/e2e/delivered.txt`, a window `x` to `delivered.x.txt`. It is the only desktop that knows who read the clipboard, so it reports `Pasted { method: FileSink }`; a real one reports `Sent`. Secrets go to `DATA/secrets.json` in every e2e build.

Teardown: `scripts/vf-agent stop` (see Cleanup).

## Doctor

Run first, and whenever anything looks off. Read-only.

```bash
scripts/vf-agent doctor        # exit 0 = every line OK
```

It checks: `DATA/e2e/pids` exists (we started it), the app / broadwayd / dbus-run-session PIDs are alive, `voiceflow e2e call ping` answers from the same PID with `headless: true`, `gdk_backend: broadway`, empty `wayland_display`/`display`, a per-data-dir `dbus_id` (`io.github.infiniv.VoiceFlow.e2e_<hash>`), the app's `/proc/<pid>/environ` has no real display, and its `VOICEFLOW_DATA_DIR` is `DATA`. It prints the last `ERROR`/`panicked` lines of `app.log`. A FAIL means: do not drive this instance; `stop` it and `start` a new one.

## Drive

All driving goes through `scripts/vf-agent` (wraps `voiceflow e2e …` with `VOICEFLOW_DATA_DIR`). The client talks to `DATA/e2e/control.sock` directly: no display, D-Bus or Tauri on the client side.

| Action | Command | Result |
|---|---|---|
| Run any command | `scripts/vf-agent call <command> ['<json args>']` | stdout `{"ok":…}` exit 0, or `{"err":{"code","message"}}` exit 1; exit 3 = no instance on the socket |
| Push-to-talk from a file | `scripts/vf-agent ptt start --audio-file <wav>` then `scripts/vf-agent ptt stop` | same session path as a hotkey hold (`Event::CliStart/CliStop`, toggle mode) with the WAV as the mic |
| Cancel | `scripts/vf-agent ptt cancel` | nothing delivered; the row and its audio stay |
| Change the desktop | `scripts/vf-agent call desktop '{"focus":{"id":"b","app":"foot","pid":123},"late_ms":60000,"move_after":1,"copy":"text"}'` | each part is optional: the window in front (`pid` is the terminal's process, for file names), a window that hangs (0 ends it), the focus moves to `other` after N more pastes, another app copies. Answers `{focus, clipboard, pastes: [[window, characters]]}`; `{}` only asks. Put the focus back to `{"id":"main","app":null}` |
| Event cursor | `M=$(scripts/vf-agent mark)` | current line count of `DATA/e2e/events.jsonl` |
| Wait for state | `scripts/vf-agent wait <Event> [--contains <s>]... --since $M [--timeout <s>]` | prints the first matching JSON line after line M, exit 0; exit 1 on timeout |

Command names and argument names are the tauri-specta ones in `app/src/lib/bindings.ts`; the e2e dispatcher (`app/src-tauri/src/e2e/mod.rs`, `dispatch`) lists exactly which are callable, plus `ping`, `stt_worker` (`pid`, `restarts`, `model` for dictation), `unload_after_ms` (an idle limit for the test; 0 is the setting again), `hotkey`, `desktop`, `deafen`, `hear`, `fake_mic` and `mic_state`. `open_dashboard` is deliberately absent.

Events in `events.jsonl` (`{"seq","t_ms","event","payload"}`): `PhaseEvent` (payload `"Idle"` or `{"Recording":…}`, `{"Transcribing":…}`, `{"Delivering":…}`, `{"Starting":…}`), `WordsEvent` (`{"text"}`, words for the pill while somebody talks), `DeliveredEvent`, `TakeEvent` (`{"id","outcome","notice"}`, a take's end), `ModelEvent`, `MeetingEvent` (10 Hz while recording), `JobEvent` (`{"id","kind":"Transcribe"|"Summarize","state"}`), `CapabilitiesEvent`, `LearnedEvent`, and the test-mode marker `AudioFileEnd {"path","kind":"Dictation"|"Mic"|"Loopback"}` when a file source has played its last sample. `LevelEvent` is not logged.

Always take the mark **before** the action, then wait with `--since $M`; a wait without `--since` matches old lines. Never `sleep` for state; the only sleeps in the recipes are the recorder's 200 ms commit lag before `meeting_stop`.

Meeting sources: any device key `file:/absolute/path.wav` opens a file-backed capture (any rate/channels → 16 kHz mono, real-time pace, then silence). Real device keys still work but open the operator's audio devices: don't.

The full loop, as one command (build, start, four steps, teardown, PASS/FAIL lines):

```bash
scripts/agent-e2e.sh                      # VF_AGENT_SKIP_BUILD=1 to reuse the binary, VF_AGENT_KEEP=1 to keep DATA
scripts/agent-e2e.sh takes worker         # only these parts: scripts/e2e/<part>.sh, each with an instance of its own; --list names them
VF_AGENT_JOBS=3 scripts/agent-e2e.sh      # three parts at a time; not on 4 cores or less, there it fails for lack of time
```

Feature recipes: [`features/README.md`](features/README.md).

## Evidence

Put every proof under `/tmp/voiceflow-verify/<run>/` with `<run>=$(date +%Y%m%d-%H%M%S)-<feature>`. It is outside the data dir, so `stop` and `rm -rf $VF_AGENT_DATA` never touch it. `scripts/agent-e2e.sh` writes its own results to `/tmp/vf-agent-results/<run>/summary.txt` (plus every reply JSON, `app.log`, `events.jsonl`, `delivered.txt`).

```bash
EV=/tmp/voiceflow-verify/$(date +%Y%m%d-%H%M%S)-dictation; mkdir -p "$EV"
scripts/vf-agent call history_list '{"query":{"search":null,"offset":0,"limit":0}}' | tee "$EV/history.json"
scripts/vf-agent collect "$EV"            # app.log, events.jsonl, delivered.txt, instance.json, pids, files.tsv, DB views
```

Proof standards:
- Exercise the user path: `ptt start/stop` (what a compositor bind runs), the same commands the dashboard invokes, `voiceflow transcribe`. Not internal setters, not SQL.
- Capture the action and the resulting state: the command and its reply, the events between the mark and the terminal event, and the end state.
- Verify side effects, not only replies: bytes appended to `delivered.txt`, the `dictations` row (via `history_list`) with timings and `delivery`, the learned dictionary entry (`dictionary_list`), the WAV header (`python3 -c 'import wave…'`), the export file on disk.
- The desktop is the one mock, and it sits below the production pipeline (`vf_output::Output`): spacing, the wait for the hotkey to come up, the window check, the clipboard check, parts and the restore still run, so `t_paste_ms` is real pipeline time (0 when the key is already up). It writes an escape code when text is sent while a `call hotkey` key is down. Say "delivered to the file sink", never "pasted".
- What headless skips was verified by observation, not by name: the app's environ has no display, its D-Bus is private, `focused_app` returns None, no mic stream is opened (`app.log` has no `mic` line). If you add a headless guard, add the observation to `doctor`.

## Cleanup

```bash
scripts/vf-agent stop          # e2e call quit, then SIGTERM/SIGKILL only the recorded app PID, its child stt-workers
                               # (pgrep -P <app pid>), the dbus-run-session PID and the broadwayd PID; prints them
rm -rf "$VF_AGENT_DATA"        # scratch only; evidence lives in /tmp/voiceflow-verify/ and survives
ls /tmp/voiceflow-verify/<run>/   # confirm the proof is still there
```

`stop` exits 1 and names any PID still alive. It renames `pids` to `pids.stopped`, removes the sockets, keeps the data dir. Run it after every failed attempt too. Never `pkill voiceflow`: the operator's own VoiceFlow may be running.

## Helpers

| Helper | Invocation |
|---|---|
| `scripts/vf-agent` | `build`, `start [DATA]`, `doctor [DATA]`, `call <cmd> ['<json>']`, `ptt start --audio-file <wav>` / `ptt stop` / `ptt cancel`, `mark`, `wait <Event> [--contains s]... [--since N] [--timeout S]`, `collect <DEST> [DATA]`, `stop [DATA]`; `scripts/vf-agent` alone prints usage |
| `scripts/agent-e2e.sh` | `scripts/agent-e2e.sh` → PASS/FAIL lines, `AGENT E2E PASS`, `results: /tmp/vf-agent-results/<run>/summary.txt`, exit 0 only on pass |
| `voiceflow e2e call/wait` | the binary itself, `VOICEFLOW_DATA_DIR=$VF_AGENT_DATA $BIN e2e call stats` (what `vf-agent` wraps) |
| `scripts/check.sh` | every CI gate plus, on Linux, clippy and tests of the `e2e` feature |

## Known failure modes

Each row is a mistake this project already made, with the check that catches it.

| Failure | Check |
|---|---|
| **A dev build opened the user's own data**, or its start was swallowed by the running release app. | `scripts/ci/check-isolation.sh` runs both under a fake HOME and a private bus. The app exits 2 when a dev or test folder touches the release one. |
| **`reset_all` said yes with files still there**, and a link in our folder could have taken somebody else's file with it. | `scripts/e2e-privacy.sh` lists what is left in the folder and reads the linked file outside again. |
| **Words in a log**: an error of an AI service quotes the text it was sent, a panic message quotes a string, a microphone is named after its owner. | `privacy.no_words_in_logs_crash_or_report` puts one word in all of those places and looks for it. |
| **"Erase everything" left a new file of the updater**: its next check began while the rest was still being erased. | `updates.erase_everything_erases_it`, and `due` in `crates/vf-update/tests/updates.rs`. |
| **A check of "not during a meeting" passed over a meeting that never started**, and the app updated itself in the middle of the test. | `scripts/e2e-updates.sh` stops at `a_meeting_starts` and at a missing model or clip. |
| **"No connection" from an instrument that counts nothing.** | `scripts/e2e-privacy.sh --self-test` (no build needed) shows both of them a real request first. |
| **One bad settings value or database row stopped the start or hid the rest.** | `scripts/e2e-data.sh` (`VF_CASES=wrong_setting scripts/e2e-data.sh` runs one case). |
| **Hyprland 0.56 takes Lua dispatchers.** `hyprctl dispatch focuswindow …` fails silently. | Agent recipes never dispatch. If a script must: `hyprctl dispatch 'hl.dsp.focus({ window = "address:0x…" })'`. `grep -rnE 'hyprctl dispatch [a-z]' scripts/` must print nothing. |
| **Focus stolen by other windows** broke half the desktop e2e runs (holds cancelled when the operator clicked elsewhere). This is why the headless file sink exists. | Assert delivery on `delivered.txt` and `delivery == {"Pasted":{"method":"FileSink"}}`; never assert on a real focused window. |
| **An external VoiceFlow instance blocked single-instance** (`io.github.infiniv.VoiceFlow.SingleInstance` answered our commands). | e2e builds key the D-Bus id by data dir and use a private bus and a per-data-dir socket. `doctor` requires the ping PID to equal the recorded app PID and `dbus_id` to end in `.e2e_<hash>`. |
| **`t_tail_ms = 0` is valid** (VAD already decoded the last segment during the hold); a `> 0` predicate failed good runs. | Predicates check `t_tail_ms` is an integer; so is `t_paste_ms`; only `audio_ms` must be > 0. |
| **transcribe-cpp's VAD file must sit beside the model.** Without it `select_model` silently starts a network download instead of loading. | `ls $VF_AGENT_DATA/models` shows both `cohere-transcribe-2.0-nano-Q4_K_M.gguf` and `silero-vad-v6.2-F32.gguf` before `select_model`; the reply must arrive with `stt model loaded:` in `app.log`. |
| **Two runs at once took the same broadway display** and the second died at launch. The socket is abstract, so testing for a file always said "free". | `vf-agent start` goes on only when its own `broadwayd` holds the listening socket (`owns_display`), and tries the next display otherwise. Two starts at once must print different `display` values in `doctor`. |
| **A take read as unfinished** (`outcome=null`): the take before it announced its end late, and `wait TakeEvent --since` took that event for its own. | Set the mark right before `ptt stop`, not before `ptt start` (`take` in `scripts/e2e/lib.sh`). |
| **Idle RSS counts the model mmap**: a 704 MB VmRSS was 157 MB anon + 335 MB model file pages. | Split: `grep -E 'RssAnon|RssFile|VmHWM' /proc/<pid>/status` for the app and the `stt_worker` PID; judge RssAnon. |
| **Windows CI unused-variable from cfg-gated code** (`ac0f7dd`): Linux clippy never sees non-Linux cfgs. | Any value used only under `#[cfg(target_os = …)]` gets `let _ = x;` or `cfg_attr(..., allow(...))`. The e2e socket is `#[cfg(unix)]` with a non-unix stub. CI on all three OSes is the real check. |
| **A struct field that only the Linux backend reads** is dead code on Windows and macOS, and `-D warnings` fails there. A test that uses it hides nothing: clippy also builds the crate without tests. | `grep -rn 'target_os = "linux"' crates/*/src/lib.rs` lists the Linux-only modules. A shared item used by nothing else gets `cfg_attr(not(target_os = "linux"), allow(dead_code, reason = "…"))`. |
| **macOS runner not picked up**: the job is cancelled with no steps after 15 min. | `gh run view <id> --json jobs --jq '.jobs[]|{name,conclusion,steps:(.steps|length)}'`: zero steps = runner infra, report it, not a code failure. |
| **`/usr/bin/time` is missing here.** | Sample `/proc/<pid>/status` (`VmHWM`, `VmRSS`) in a loop instead of `time -v`. |
| **A 2-hour meeting peaks at ~2 GB** because `vf_stt::worker::read_wav` loads the whole file. | For long-recording perf, sample the worker's `VmHWM` during `recording_transcribe`; expect it to scale with file length (known limitation, not a leak). |
| **`recording_transcribe` after auto-transcribe queued a second job** (two `JobEvent … "Done"`). **Fixed:** `JobQueue::enqueue` refuses a job whose recording + kind is already queued or running. | vf-meetings test `enqueue_is_idempotent_per_recording_and_kind_while_queued_or_running`; agent-e2e keeps auto-transcribe on, presses Transcribe right after `meeting_stop` and asserts `step4.one_transcribe_job`. A Transcribe after the auto job finished is a new job, by design. |
| **The app heard its own paste as the talk key** (Ctrl+Shift or Ctrl+V as talk key: a new take started, or the next part of a long text waited for itself). Only evdev can skip our keyboard; the compositor, the portal and X11 report it. | `vf_input::Hands::edge` drops those edges. `the_apps_own_paste_starts_nothing` for X11 and the hotkey protocol, two tests in `hands.rs` for the portal and raw listeners, agent-e2e `desktop.own_keys.*` (`VOICEFLOW_HEARS_ITSELF=1`). |
| **The system check said "Works" about a way to paste that no code had** (GNOME and KDE before U17; the pill on X11). | `app/src-tauri/tests/paste_methods.rs` goes over every desktop, session and package. `VOICEFLOW_FACTS='{"session_type":"wayland","wayland_display":true,"desktop":"GNOME"}' scripts/vf-agent start` runs the app as if on such a desktop; agent-e2e `desktop.*` does it for GNOME and KDE. |
| **Cargo.lock without a new dependency** stops `test_release.py` in its licence list, with no word about the lock. | `cargo metadata --offline >/dev/null` writes the lock; it builds nothing. |
| **GTK needs a display**: without one, tao panics in `gtk::init` before `--headless` matters. | `vf-agent start` provides broadway; never "fix" it by exporting `WAYLAND_DISPLAY`. `doctor` checks `gdk_backend: broadway`. |
| **Pill missing on the first press after 30 s idle**: the overlay was destroyed when idle and recreated on `Recording`; the new webview loaded after that press's `PhaseEvent` and never showed it. | The overlay window follows settings, not phases: `windows::sync_overlay` creates it at startup and on `ui.overlay` on, destroys it only on `ui.overlay` off (`overlay_follows_settings_not_phases` test). `grep -n destroy app/src-tauri/src/windows.rs` shows only the settings-off path. Headless never creates it, so prove overlay changes with that test and `scripts/pill-check.mjs` (loads and reloads the page during a take), not agent-e2e. Measured cost of keeping it: WebKit web process 144 MB VmRSS, 22.5 MB of it RssAnon. |
| **The pill light drew every frame of the display** after its loop learned to sleep between frames: headless Chromium stamps a frame about 16 ms before it runs it, so subtracting that lag woke it one frame early and doubled the CPU. | `scripts/pill-check.mjs` counts drawn frames: `motion.at_most_30_frames_a_second`. |
| **A pill picture taken too early** shows a flat ribbon: the voice needs about 4 s to cross the pill. | `pill-check.mjs` waits 4.5 s before it takes a recording state. |
| **A quiet take came back empty**: the voice gate heard nobody, so nothing was decoded. | The gate only finds pauses. agent-e2e `takes.quiet_take_is_delivered` divides the clip by 600; vf-stt's fake-engine tests cover the rest. |
| **The model writes "Okay." or "Yeah." on an empty tap** once nothing filters it. | agent-e2e `takes.empty_tap_pastes_nothing`; `bench/stt/bench.py` set `taps-heldout` counts it over 750 sounds. |
| **A clear voice gave no text**: with much quiet around a few words the model answers as if nobody spoke. The old probe skipped takes with less than a second of speech, so no run saw it. A re-check with silence after the take finds only a third of them, and each part decoded alone makes words out of clicks. | agent-e2e `takes.drowned_words_are_found` and `takes.retry_drowned_words`; `cargo test -p vf-stt drown`. Rates: `bench/stt/quiet.py`. When you change the rule, run it on the lost takes and on `hush`, `taps` and `taps-heldout`. |
| **A learned word stayed active** and changed what every later predicate read. | agent-e2e deletes its rule after `step3.second_delivery_learned`. |
| **`agent-e2e.sh` edited while it ran**: bash reads a script as it goes, so the run mixes old and new lines. | Stop your run, then edit. A summary without `AGENT E2E PASS` is not a pass. |
| **Which pill was on screen?** Phases do not say how a take ended. | `wait PillEvent --since $M`, or `call pill_state` for now. agent-e2e `pill.*` compares the whole order for each outcome. |
| **Sound cues default to on** (`audio.cues = true`, played in-process through cpal on the default output). The v1 import used to read `~/.VoiceFlow` and the keyring at every start; now only a button starts it, and a test build needs `VOICEFLOW_V1_DB` as well. | Only drive `--headless` builds: `doctor` requires `headless: true`; `app.log` must have no `v1 import` line. |
| **`a && b &` backgrounds a subshell**, so `$!` is the subshell, not `b`; killing it orphaned a test `broadwayd`. | Start each long-lived process as its own simple command before `&`. `vf-agent stop`/`doctor` only signal a PID whose `/proc/<pid>/cmdline` still matches (`--headless`, `stt-worker`, `dbus-run-session`, `broadwayd`). After a run, `pgrep -a broadwayd` lists none of ours. |
| **The old e2e killed workers by name** (`pkill -f "$BIN stt-worker"`). | `vf-agent stop` kills `pgrep -P <app pid>` children only and reports any survivor. |
| **Lost key releases on Hyprland.** A Lua release bind that names modifiers misses key orders, so the app believed the key was down and every paste waited 2.15 s; a second press could end as a stuck hold. `ptt` recipes never saw it because they skip the hotkey path. | `call hotkey` drives that path headless: agent-e2e `hotkey.*` (tap-tap, hold, 400 ms second press, one release lost, no releases). Unit: `cargo test -p voiceflow --features e2e`, vf-input `hands`/`watchdog`, vf-platform `hyprland_hotkey_row_is_ok_once_the_binds_report_every_release`. |
| **Takes were lost without a trace**: a crash, a cancel, an empty transcript or a failed model left no row and no audio, and a press during a paste was refused. | agent-e2e `takes.*`: noise, missed speech, cancel, retry, audio switch off, a hold during a paste, `kill -9` after 8 s. `cargo test -p vf-core every_take_ends_exactly_once` runs the machine 20,000 times. |
| **A microphone unplugged while idle** still looked open: the next take recorded nothing for 3 s and was lost. | The key press checks when audio last came in. `cargo test -p vf-audio a_microphone_that_died`; agent-e2e `mic.*`. |
| **The start sound passes for a first word** when a microphone is judged, and the stop sound would land in the 80 ms after the key. | The start sound waits until nothing is looked for (`Mics::quiet_for`), and the others wait for the end of the tail (`Actor::tail`). `cargo test -p vf-audio the_start_sound_waits`; agent-e2e `takes.the_start_sound_is_not_a_word`. |
| **"Pasted" was reported when nothing was**: the window had changed, hung, or another app had copied. The old file sink always said yes, so no run could see it. | agent-e2e `delivery.*` and `pill.names_*`. `cargo test -p vf-output` has one test per outcome and per disturbance. |
| **A picture came back cut at 64 KiB** after a paste: we read the old clipboard through a pipe that was non-blocking on the other app's end too. A password lost its "do not store" mark the same way. | `cargo test -p vf-output clip::` runs our clipboard thread against a small Wayland compositor in the test (`linux/compositor.rs`), with a 300 KB picture. It also fails if the middle-click selection is written. |
| **A page said "below" and nothing was there.** The light draws nothing in a strip lower than 140 px, so step 2 of setup was empty in the smallest window. jsdom has no layout and saw nothing. | `scripts/setup-shots.mjs <dir>` opens every state of setup in a headless Chromium, light, dark and small. It fails on a missing light, sideways scrolling, a cut or wrapped button, or words on the light. Look at the pictures too. |
| **A failed voice detector download looked like a download that never started**: it comes before the speech model and failed under its own id, which no page shows. | `download_model` also reports the failure under the id that was asked for. NOT covered by a test: it needs a dead network, see U16 in `docs/v2/LAPTOP-CHECKS.md`. |
| **A dictation made before the speech model was there stayed unwritten.** | agent-e2e `setup.kept_while_the_model_is_missing` and `setup.written_when_the_model_arrives`. |
| **A page test failed only on a busy machine**: it sent an event before the page's listener was in place, and the event was lost. | In `Onboarding.test.tsx` `tryIt` waits for a listener of its own first. Run a test that sends events 5 at a time, 15 times or more, before you trust it. |
| **A failed microphone test never ended**: the test kept its own sender, so the page waited 5 s to say that there is no microphone, and the unit test that found it hung for good. | `cargo test -p vf-audio a_microphone_connected_late`. Waits in those tests give up after 5 s. Run tests under `timeout`. |
| **`step5.full_disk` failed with 1.0 s on a quiet machine**: new steps made the logs longer, the limit follows the largest file, and the loop that waits for it gave up before the recording got there, so the clock started early. | The loop now waits as long as the limit needs and prints an INFO line if it runs out. |
| **A page named a command, path, key, setting or feature that was not there**, or a folder only one computer has (the old README, and this skill). | `node scripts/lint-docs.mjs`, part of `scripts/check.sh`. It can't tell whether a sentence is true: when you change what the app does, search the pages for it. |
| **The app downloaded a model in a test run**: the linked test model was not there, and a link to nothing counts as a missing model. | `vf-agent start` stops with the command that fetches it. |
| **A delete could follow a stored path anywhere.** | `cargo test -p vf-store files_outside_the_data_folder_are_never_deleted` (absolute path, `..`, symlink). |

## Maintenance

When the app gains a command, add it to `dispatch` in `app/src-tauri/src/e2e/mod.rs` and to the matching feature file. When a recipe breaks, fix the recipe or the app, add the check, and rerun `scripts/agent-e2e.sh` three times. `/maintain-verification-skill` keeps the feature map honest as the app changes.
