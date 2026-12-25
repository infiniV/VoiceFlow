# Architecture
Judged at `7b271b0`. I read the Rust in `crates/` and `app/src-tauri/`; examples, some test files and the macOS/Windows/uinput backends only in part.
**Measured** = I ran it here on 2026-12-24. **Read** = traced in code, not run. **LOG** = claimed in `LOG.md`. **Guess** = judgement.
Evidence and scripts are in `architecture/`; the probe code is on branch `q-architecture` (`a5e11af`, not pushed). `DECISIONS.md` is applied: command mode, Type mode, media pause and the prompt library are out; audio is kept about a day; the mic closes when idle.

## 1. Verdict
1. **Your speech exists only in RAM until the paste finishes.** At least ten ordinary paths drop it (§2 Q4); I reproduced eight. Fix: write audio to disk as it arrives, with a database row before the first sample. Everything else can then be retried.
2. **The 2.15 s delay comes from state kept outside the state machine.** Hyprland loses the release, the user's second press becomes "release + press", the reducer refuses that press but `hold_down` stays true, and delivery waits out its 2 s cap. Reproduced (`hold-down-probe.txt`).
3. **A meeting transcript makes dictation slow.** Release-to-text went from 1–6 ms (n=3) to 1,565 and 2,907 ms (n=2) while a meeting job ran in the second worker, and the two workers held 1,028 MB (PSS). One worker with a live lane fixes both.
4. **Talking again too soon is lost.** While a take is decoding or pasting, a new hold only plays a "busy" sound (`dictation.rs:195`). For people dictating prompts back to back this hurts more than any missing feature.
5. **Ten crates and a contracts file are leftovers of building with ten agents.** Go to two crates. The code inside them is mostly good; the seams are what failed.

## 2. The hard questions
### Q1. What would the design be today?
One Tauri process, one speech worker process, one library crate with no Tauri in it, and a **take** as the central object: a file and a row that exist from key-down until about a day later.

| Option | For | Against | Decision |
|---|---|---|---|
| A. Today: 10 crates + app, 2 worker processes | Leaf edits recheck in 1.4–2.0 s | Rules for one take live in 5 places; types meet only in `vf-core`; second worker costs RAM and speed | No |
| **B. 2 crates (`vf` + app), 1 worker** | One place per idea; tests and worker need no WebKit; a later daemon stays possible | Whole-library recheck 2.5–4.1 s (measured, n=3) against 1.4–2.0 s | **Yes** |
| C. Headless daemon + separate UI process | A GTK or WebKit crash cannot stop a recording | The pill is a webview, so WebKit stays loaded anyway; 55 commands and 9 events need a second IPC; macOS permissions attach to the process | Not now |
| D. No worker, engine in the app | Least code | A GPU fault takes down the recorder; memory is not returned on unload | No |

Handy, the closest comparable app, has the same shape as B: one Rust crate and an `engine_supervisor` child process (source tree read on GitHub, 2026-12-24).
**Would change my mind towards C:** real crash reports of the main process while recording. The journal already limits that damage to a restart.

### Q2. Do the crates, contracts and traits earn their keep?
- **Crates: no.** Merging costs 1–2 s per check. The rule "no `vf-*` crate depends on another" caused real duplicates: two WAV writers (`vf-audio/wav.rs`, `vf-meetings/wav.rs`), three resamplers (`resample.rs`, `worker.rs`, `playback.rs`) and two meeting summarizers. The better summarizer (`vf-llm/summary.rs`, which fills v1's `{transcript}` placeholder) is never called; `meetings/jobs.rs:306` is, and it ignores the placeholder.
- **Contracts file: delete.** It has already drifted. It says a partial is one segment, the worker sends all text so far (`worker.rs`, `d.text()`), and the pill appends it (`view.ts:266`), so the pill repeats text. Types and tests are the contract.
- **Traits:** keep where two real implementations exist or the fake is worth a lot: `Injector`, `ClipboardSink`, `CaptureSource`, `TextGenerator`, `SecretStore`, `Clock` (runs a 2 h recording in seconds), worker `Engine`. Delete `SpeechEngine` (one implementation; tests can use the real client with a fake worker, as `tests/supervisor.rs` does), `Typer` and `Players` (their features are gone).
- **Dead code:** `stt.incremental` is a visible toggle nothing reads. `watch_devices` has no caller. `MatchMode::Fuzzy` has no producer. `RemoteDesktop`, `XxHotkey` and the portal clipboard are offered in capabilities but not implemented.
- **Broken by the seams:** changing CPU/GPU in settings does nothing until restart, because `load_model` returns early when the model id matches (`core.rs:135`). Measured: same worker PID before and after.

### Q3. Is the state model right?
The pure reducer is right. Its boundary is wrong. **Dictation state outside it:**

| State | Where | What goes wrong |
|---|---|---|
| `hold_down` | `core.rs:82` | True after a refused press: the 2 s delay |
| `lang_override`, `command_next`, `command_held` | `core.rs:84,86,418` | One-shot flags that can arm the wrong take; cleared in three places |
| `Watchdog.held`, `Matcher.pressed` | `vf-input` | Two more opinions about which key is down |
| `Actor.session` (capture, pump, draft, hits, PCM) | `runtime.rs:24` | Stays set in Idle and Failed, holding audio nobody can reach |
| `mic`, `mic_test`, `Router.tx` | `core.rs:78`, `capture.rs:20` | Mic test and a take overwrite each other's channel (read) |
| `LAST_USE`, `IDLE` statics | `idle.rs:12` | A copy of the phase |
| Supervisor `session`, `info`, `cpu_only` | `supervisor.rs` | Replaced under a live take by a model change |
| Policy and settings | re-read at every step in `runtime.rs` | A settings change mid-take changes that take |
| Error timer, detached cleanup tasks | `runtime.rs:215`, `command.rs:73` | The timer and `Input::Cancel` carry no take id: a late one hits the wrong take (read) |
| Overlay `partialText`, `pending_audio` (e2e) | `view.ts:117`, `core.rs:90` | A second copy; a one-shot flag |

**Impossible states the types allow today:** recording with no mic (`Capture::None`, `runtime.rs:251`); a hold with no key down and no limit (the 18 minute recording); Idle or Failed still owning a session; Delivering for ever, since it has no deadline and ignores Cancel; a reply for a request nobody made (the protocol has no ids); a meeting job `Running` with no process (measured after a kill: still `Running 0.245` after restart).

**The machine I would build.** This compiles, and 105,495 random takes over 20,000 runs each ended exactly once, even when nothing but the clock answered (`architecture/take_machine.rs`, 307 lines with tests). The two halves are independent, so a new take can start while the last one is pasting:

```rust
pub enum By  { Held(Key), Latched }
pub enum Mic {                                             // exactly one take can own the mic
    Closed,
    Opening { take: TakeId, by: By, since: Ms },           // key down, device starting; pill says "starting", not "listening"
    Live    { take: TakeId, by: By, since: Ms, voice: Ms },
    Ring    { until: Option<Ms> },                         // open, no take, pre-roll filling; None = device too slow to ever close
}
pub enum Pipe { Idle, Busy { take: TakeId, stage: Stage, due: Ms, waiting: VecDeque<TakeId> } }   // every stage has a deadline
pub enum Stage { Decoding { retried: bool }, Polishing { text: String }, Ready { text: String }, Delivering { text: String } }
pub enum Outcome  { Delivered(Delivery), NoSpeech, TooShort, Cancelled, Failed(Fault) }           // every take ends in exactly one
pub enum Delivery { Pasted { read_by_target: bool }, Copied { why: String } }
pub enum Fault    { MicFailed(String), MicTooSlow, Journal(String), Decode(String), DeliverTimeout }
pub enum Event { Press(By), Release(Key), Stop, Cancel, MicOpened(TakeId), MicFailed(TakeId, String), Voice(TakeId),
    JournalFailed(TakeId, String), Decoded(TakeId, Result<String, Fault>), Polished(TakeId, Option<String>), Landed(TakeId, Delivery), Tick }
pub enum Effect { OpenMic(TakeId), CloseMic, Begin(TakeId), Seal(TakeId), Decode { take: TakeId, cpu: bool },
    Polish { take: TakeId, text: String }, Deliver { take: TakeId, text: String }, Finish(TakeId, Outcome) }
pub struct State { pub mic: Mic, pub pipe: Pipe, pub next: u64 }
impl State { pub fn step(&mut self, ev: Event, p: &Policy, now: Ms) -> Vec<Effect>; }
```

- **Lost release:** a second press of the key ends the take and is used up; it never starts another. The Watchdog and `hold_down` go away.
- **Modifiers:** if a new hold is in progress when text is ready, it waits in `Ready` until that key is up. No probe, no 2 s cap.
- **Stuck key:** a hold with 60 s of silence is sealed and transcribed, a latched take after 5 minutes. Nothing is thrown away. (Times are guesses.)
- **Frozen at `Begin`:** language, model, cleanup and target window are copied into the take's row, so later changes cannot touch it.
- Cues, pill text and tray are derived from `State`. UI code never tracks a phase.

**Closing the mic when idle.** After a take the mic stays in `Ring` for 20 s (guess), so back-to-back prompts keep their pre-roll. A cold start has none. Two measurements decide per device whether it may close: (1) `open_ms`, key-down to first sample, stored for each cold take; (2) **clipped start**, speech already above the VAD threshold in the first 50 ms of a cold take. If p95 `open_ms` over the last 20 cold takes is above 120 ms, or one clipped start is seen, the device is pinned open (`until: None`) and the settings page says why. The start cue plays at `MicOpened`, never at key-down. I did not measure open times, because that means opening the operator's mic; 120 ms is a guess to replace in unit 3.

### Q4. What happens to the words at each failure?
| Failure | Today | Evidence | New design |
|---|---|---|---|
| Worker crash mid-hold | **Kept.** RAM copy replayed, tail 888 ms | measured | Same request re-sent; audio read from the file |
| GPU fault | **Kept.** CPU restart and replay. But CPU-only then lasts until the model is reloaded | unit test, read | CPU retry for this take; GPU tried again next load |
| Worker hang | Up to 120 s frozen, then replay | read | Deadline 30 s, then CPU, then a row with Retry |
| Ordinary decode error | **Lost.** `Failure::Fatal`, session cleared | measured | Retried once, then a row with Retry |
| Model changed mid-hold | **Lost:** "no session" | measured, real models | Model is frozen per take |
| Key released before the model has loaded (over 3 s) | **Lost** | measured on supervisor | Decode waits; audio is on disk |
| Cancel during a load, then dictate | **Next take lost:** "unexpected reply to Finish" | measured | Every reply names its job |
| Nothing recognised | **Vanishes:** no row, no audio even with "keep audio" on | measured (9 s of noise) | Row "No speech found", audio, Retry |
| Last word under 250 ms after a pause ("yes", "no") | **Dropped** by the VAD floor, `worker.rs:167` | measured, fake VAD | Models agent owns the threshold; the audio is always there |
| Mic unplugged or missing | Pill records nothing, then Idle. Stream errors are only logged (`capture.rs:124`) | read | `MicFailed` seals what was heard, says so, reopens |
| Disk full, dictation | Text pasted, row lost, only a log line | read | See below |
| Disk full, meeting | **Lost from then on.** Timer keeps counting; error appears only at Stop | measured with a file-size limit | Writer error stops the recording at once and shows it |
| App killed mid-take | **Lost.** No file, no row | measured, SIGKILL | Next start finds the file, transcribes it, adds it to history. Never pastes it |
| Target window closed or focus moved | Keys go to whatever has focus, reported `Pasted`; clipboard restored 1.5 s later | read | Compare with the frozen target. If it differs: copy, and say "Copied, window changed" |
| Paste not read by anyone | Reported `Pasted` | read | `read_by_target: false`: leave the text on the clipboard. The clipboard code already tracks reads (`restore.rs`) |

**The design that makes loss impossible, up to the disk itself:**
1. `Begin` creates `takes/<id>.wav` and its row before the pill says "listening". The capture thread writes to the file; the worker reads the file. Audio never travels as a RAM-only copy.
2. Every take ends in one `Outcome`, written to its row. No outcome deletes audio. Only the sweep does.
3. **Sweep:** audio goes 24 h after the take ends, or after recovery following a crash. Starred takes keep it. At 32 KB/s an hour of speech is 115 MB. With the switch off, audio goes at `Delivered`; a failed or empty take still keeps its audio for the 24 h, because that is the only copy of the words.
4. **Disk full:** keep a 20 MB spare file (about 10 minutes of audio). When a write fails, delete it, continue, and warn. If the spare is gone at key-down, refuse to record and say why. Refusing before you speak loses nothing.
5. **Startup:** any `takes/*.wav` without a finished row is recovered. This scans files, not rows, so it works even if the row insert failed.
6. Force a sync every 2 s, as `vf-audio/wav.rs` already does. A process kill loses nothing already written; a power cut loses at most about 2 s.

### Q5. Worker protocol and lifetime
**Memory, measured:** on CPU the worker is 467 MB PSS, of which 353 MB is the mapped model file the kernel can drop and 114 MB is real. The headless app adds 87 MB. The live Vulkan build (swapped, debug): app 55, worker 110, pill webview and its network process 87 = 252 MB, plus 547 MB of video memory. So "700 MB" is mostly reclaimable cache. The waste is the second worker.

```rust
enum Request { Load { model: PathBuf, vad: PathBuf, compute: ComputePref, slot: Slot }, Open { job: JobId, wav: PathBuf, ch: Channel, from: u64, lane: Lane, opts: SttOptions },
               Grown { job: JobId, frames: u64, sealed: bool }, Drop { job: JobId }, Quit }
enum Reply   { Loaded { slot: Slot, info: EngineInfo }, Piece { job: JobId, start_ms: u64, end_ms: u64, text: String },
               Done { job: JobId, heard: Heard }, Failed { job: Option<JobId>, fault: Fault } }
enum Lane { Live, Batch }   enum Slot { Live, Batch }
```

- **One operation for everything.** A dictation is a file that is still growing; a meeting is one that is finished. This replaces both `Dictation` and `transcribe_file`.
- **Live beats batch.** At key-down the batch lane stops after its current chunk (at most 28 s of audio, about 2 s of CPU work, extrapolated from 0.7–0.8 s for 11 s). Usually that is over before you let go.
- **Pieces are saved as they arrive.** After a crash, a two-hour meeting continues from the last piece (`from`) instead of starting again.
- **Lifetime:** one process. Unload after 15 idle minutes by default instead of never, reload at key-down. Load p50 is 176 ms on CPU, 722 ms on Vulkan (LOG, n=10), and speech is on disk meanwhile. A new Vulkan binary needs 13 s once: do that load at startup, not at the first key press.
- A meeting with a different model uses the batch slot, freed when the job ends.
- **Would change my mind:** if one 28 s chunk takes over 4 s on slow laptops, cut batch chunks to 10 s.

### Q6. What is good enough to keep untouched?
I ran the suites for text, output, store, meetings and the supervisor: 104 tests pass, 6 of them my own print-only probes. A full workspace run did not finish.

| Keep | Why, and how I checked |
|---|---|
| `vf-text`: rules, replace, align, learn | Read; its table and learning tests pass. Remove only the fuzzy path |
| `linux/clip.rs`, `restore.rs`, `vkbd.rs` | Read; restore tests pass. Reads are tracked per selection. Clipboard managers may count as a read, so treat it as evidence, not proof |
| Meeting `recorder.rs` lanes and clock | Ran its 2 h drift simulation. Change only how writer errors surface |
| `vf-audio`: `Router` pre-roll, `Resampler`, `decode.rs` | Read only. Its WAV writer, which has a kill test, becomes the only one |
| Worker `tc.rs`, `Engine`, crash replay | Killed the real worker mid-hold: text came back |
| `download.rs`, catalog, LLM clients, cleanup validator, secrets | Read only: resume, checksum, atomic rename; no live provider tried |
| SQLite migrations, WAL, FTS; chord parsing, portal | Store tests pass, search worst case 13 ms over 50k rows (LOG); hotkey code read only |
| `vf-agent` and e2e mode | Every live probe here used it. Extend it |

### Q7. Will the data model last for years?
Not yet. Migrations and FTS are sound, but eight things will hurt:

1. **One unknown enum value rejects the whole settings document** (measured: "unknown variant `Sepia`"). Startup then uses defaults (`core.rs:217`), and the next save overwrites everything. Fix: parse per section, and keep the last good copy.
2. **One unknown value in one row makes the whole history list fail** (measured). Fix: unknown values decode to `Other`. This matters now, because removing Type mode removes `Typed`.
3. **A newer schema stops the app from starting** (measured in the store, startup path read). Fix: copy the database before migrating; if it cannot open, set it aside and still record.
4. **No global ids, no `updated_at`, no deletion marks**, so two machines can never merge.
5. **Absolute audio paths, and files we do not own.** The retention sweep deleted v1's audio in my test, although the design promises never to touch `~/.VoiceFlow`. Fix: relative paths, and delete only inside our data directory.
6. **The dictionary is stored twice**, as `heard_as` and as `rules`. Removing a heard form in the UI leaves its rule active (`commands.rs:439`, read). Merge them.
7. **Retention deletes learning evidence** (`corrections` cascade). Keep the edit pairs, drop the text.
8. **Days are UTC** (`dictations.rs:212`), so "today" is wrong away from UTC. `zero_edit_rate` counts only edited rows, so it cannot show unedited dictations.

```sql
-- V3, an ALTER-style migration; existing rows get ids and state 'done'
dictations  + uid TEXT UNIQUE, state TEXT ('capturing'|'working'|'done'|'empty'|'cancelled'|'failed'), error TEXT, ended_at TEXT,
              tz_min INTEGER, frozen TEXT /* language, model, cleanup, target */, audio TEXT /* relative; NULL after the sweep */,
              open_ms INTEGER, clipped_start INTEGER, updated_at TEXT, deleted_at TEXT
terms       (uid, term, kind, expansion, status, source, app, updated_at, deleted_at)          -- replaces dictionary
spellings   (uid, term_uid, heard, app, status, hits, last_hit_at, updated_at, deleted_at)     -- replaces rules
corrections : dictation_id ON DELETE SET NULL; pasted and fin columns dropped, ops kept
recordings  + uid, updated_at, deleted_at, audio relative; recording_segments + FTS            -- meetings are not searchable today
settings    (scope 'shared'|'device', section, json, updated_at)
```

**Sync by file:** never put the SQLite file in a synced folder. Later, each device appends changes to its own `sync/<device>/<month>.jsonl` and imports the others, newest `updated_at` wins, for terms, spellings and shared settings only. V3 makes that possible without another migration. Do not build it now.

## 3. Keep / change / delete
| Module | Decision |
|---|---|
| `vf-core/dictation.rs`, `runtime.rs`, `idle.rs`, `history_audio.rs`, `watchdog.rs` | **Replace** with `take/` |
| `core.rs` | **Split:** wiring stays in the app; model loading, meetings and recovery move to their modules |
| `commands.rs` (965 lines) | **Thin:** learning and meeting logic moves into `vf`; commands only translate |
| `supervisor.rs`, `worker.rs`, `protocol.rs` | **Rewrite** around jobs and files; keep `tc.rs` and the process handling |
| `vf-platform` | **Split:** GTK overlay and WebKit settings move to the app; the probe's GIO calls become zbus, so `vf` needs no GTK |
| v1 importer | **Keep**, but run it only when the user presses Import; today it runs on first start (`core.rs:214`) |
| The four features, `selection.rs`, `CONTRACTS.md`, `SpeechEngine`, `Typer`, `Players`, fuzzy matching, second WAV writer and summarizer, most examples | **Delete** |

### Target module map
```
crates/vf/src/      no Tauri, no GTK
  take/     machine.rs (pure)  journal.rs  actor.rs  recover.rs
  audio/  stt/  text/  llm/  deliver/  hotkey/  desktop/  meeting/  store/  settings.rs  ids.rs
app/src-tauri/src/  main.rs cli.rs commands.rs events.rs windows.rs tray.rs overlay.rs e2e/
```

```rust
// take: the only module that knows what a dictation is
pub fn spawn(deps: Deps) -> Takes;
impl Takes { pub fn send(&self, c: Control); pub fn view(&self) -> watch::Receiver<View>; pub async fn retry(&self, id: TakeId, model: Option<ModelId>) -> Result<String>; }
pub fn recover(dir: &Path, store: &Store) -> Vec<TakeId>;
// audio
impl Mic { pub fn open(key: Option<&DeviceKey>, lost: impl Fn(String) + Send + 'static) -> Result<Mic>; pub fn start(&mut self, sink: Sink) -> Result<()>; pub fn stop(&mut self); }
pub fn devices() -> Result<Vec<DeviceInfo>>;   pub fn decode_to_wav(src: &Path, dest: &Path) -> Result<DecodedInfo>;
impl WavWriter { pub fn create(p: &Path, channels: u16) -> Result<Self>; pub fn write(&mut self, s: &[f32]) -> Result<()>; pub fn finish(self) -> Result<u64>; pub fn repair(p: &Path) -> Result<WavInfo>; }
// stt
impl Stt { pub fn new(exe: PathBuf) -> Self; pub async fn load(&self, m: &ModelSpec, c: ComputePref) -> Result<EngineInfo>; pub fn open(&self, j: Job) -> JobHandle; pub fn info(&self) -> Option<EngineInfo>; }
impl JobHandle { pub fn grown(&self, frames: u64); pub fn seal(&self, frames: u64); pub async fn next(&mut self) -> Option<Progress>; }   // dropping it cancels the job
// text
pub fn finish_text(raw: &str, cfg: &Text, terms: &Terms, app: Option<&AppId>) -> (String, Vec<Uid>);   pub fn learn(pasted: &str, fixed: &str, terms: &Terms) -> Learned;
// llm
pub async fn cleanup(p: &Provider, model: &str, text: &str, ctx: &CleanupCtx) -> Result<String>;   pub async fn summarize(p: &Provider, model: &str, transcript: &str, prompt: Option<&str>) -> Result<Summary>;
// deliver
pub fn target() -> Option<Target>;   impl Output { pub async fn paste(&self, text: &str, to: Option<&Target>, cfg: &OutputCfg) -> Delivery; pub async fn copy(&self, text: &str) -> Result<()>; }
// hotkey, desktop
pub async fn listen(caps: &Capabilities, keys: &Hotkeys, tx: mpsc::Sender<KeyEdge>) -> Result<Handle>;   pub fn probe() -> Capabilities;   pub fn report(c: &Capabilities, s: &Settings) -> CapabilityReport;
// meeting
impl Meetings { pub async fn start(&self, mic: Option<DeviceKey>, loopback: Option<DeviceKey>) -> Result<RecordingId>; pub async fn stop(&self) -> Result<Recording>; pub fn transcribe(&self, id: RecordingId); pub fn export(&self, id: RecordingId, f: ExportFormat) -> Result<PathBuf>; }
// store: learning is one transaction, not five calls from commands.rs
impl Store { pub fn open(p: &Path) -> Result<Store>; pub fn begin_take(&self, t: &NewTake) -> Result<()>; pub fn finish_take(&self, id: TakeId, o: &Finished) -> Result<()>; pub fn apply_learned(&self, l: &Learned) -> Result<()>; pub fn sweep_audio(&self, now: Time) -> Result<Vec<PathBuf>>; }
```

### Expected change in lines
Today: 25,208 lines of Rust (16,959 production, 8,249 tests and examples).

| Change | Rust lines | Basis |
|---|---|---|
| Four removed features | about −1,980 | insertions of `81ca854`, `de38c3d`, `932efd6`, `570b9f7`, less trailing space and frontend files; plus about −250 TypeScript |
| Duplicates, dead code, thinner app layer, worker rewrite, benchmark examples | about −1,950 | estimate |
| Journal, recovery, V3, target check, mic lifecycle, lanes, new tests | about +1,000 | estimate |
| **Total** | **about −2,900, to about 22,300** | ±800; also −420 lines of `CONTRACTS.md` |

## 4. Build units
Each step leaves a working app. `[P]` marks units that can run beside the one before them.

1. **Remove the four features** and `stt.incremental`. Owns their files, settings fields, UI and tests; keeps old `Typed` rows readable. *Check:* a history with a `Typed` row still lists, and `rg "OutputMode|pause_media|command_next|CleanupPrompt"` finds nothing.
2. **Merge into two crates**, moves and import paths only, plus the GTK split. Must run alone: it touches every file. *Check:* `cargo tree -p vf` shows no `gtk`, `webkit2gtk` or `tauri`; `scripts/check.sh` passes.
3. **Take machine, journal, mic lifecycle.** Owns `take/`, `audio/capture.rs`; deletes `runtime.rs`, `idle.rs`, `watchdog.rs`, the atomics. Includes V3's `dictations` columns. Until unit 4 it still sends audio to today's worker, and retries from the file. *User gets:* no 2 s delay, talk again at once, nothing vanishes. *Checks, all failing today:* SIGKILL 8 s into a take, restart, the text is in history; 9 s of noise gives a row with audio; lost release plus second press delivers without the wait; a hold started while the last take is pasting is transcribed; first sample time and `clipped_start` recorded for each cold take.
4. **One worker, jobs with ids, live lane.** Owns `stt/`; `meeting/jobs.rs` moves onto it. After 3. *Checks:* release-to-text during a meeting job stays under 300 ms for holds of 3 s or more (1,565 and 2,907 ms today); killing the app mid-job continues it after restart; changing compute changes the worker; the four supervisor probes on `q-architecture` return text.
5. **[P with 4] Delivery that tells the truth.** Owns `deliver/`. Frozen target, read tracking, deadlines. Coordinate with the dictation-loop agent. *Check:* target closed before release gives `Copied`, with the text still on the clipboard.
6. **[P with 4] Rest of the data model.** Owns `store/`, `settings.rs`, `text/learn.rs`. Terms and spellings, tolerant decoding, relative paths, backup before migration, meeting search. *Check:* the `Sepia`, `Handed` and v1 audio probes on `q-architecture` turn into passing tests.
7. **[P with 6, after 4] Meetings.** Owns `meeting/`. Writer errors stop and show; one summarizer; interrupted jobs resume. *Check:* under a file-size limit the recording reports the error within 1 s.
8. **Thin the app layer**, delete `CONTRACTS.md`, replace it with a one-page `docs/architecture.md`. Last.

Two small fixes can go in with unit 1: stop logging dictated text (`runtime.rs:201` logs the whole cleaning phase at info level, `commands.rs:313` logs learned words), and stop the pill repeating partial text (`view.ts:266`).

## 5. Cut list
**Remove:** the four decided features; the "Decode while you speak" toggle; fuzzy rules; `XxHotkey`, `RemoteDesktop` and portal clipboard from the capability list until they exist; v1 import at first start.
**Considered and rejected:** a daemon and UI split now (Q1); one crate including Tauri (tests and worker would link WebKit); keeping two workers at low priority (still two models in memory); PCM over the pipe plus a separate journal (two copies that can disagree); event sourcing for history (the row and the file already say it all); building sync now.

## 6. Questions for the operator
1. **With the audio switch off, may a failed or empty take keep its audio for 24 h?** Default: yes. It is the only copy of the words.
2. **After a crash, add the recovered text to history, or also put it on the clipboard?** Default: history and a notice only.
3. **Should Cancel also keep audio for the 24 h?** Default: yes, shown in history as cancelled, so a wrong press can be undone.
4. **Unload the model after 15 idle minutes by default?** Default: yes. It returns memory at the cost of a reload on the next key press.

## 7. Not verified
Real microphone open times; unplugging a mic; the target-window cases on a live desktop; macOS and Windows behaviour; the effect of the new design on accuracy. The memory figures come from debug builds. The dictation-under-load figures are two runs on a busy machine: trust the direction, not the exact ratio.
