# VoiceFlow v2.0.0 plan

## What changes

VoiceFlow v2 replaces the Pyloid app (PySide6 + Qt WebEngine + Python faster-whisper, 868 MiB Linux AppImage) with Tauri 2.13 + React 19 + a Rust core, with local speech-to-text on transcribe.cpp. The user-visible changes:

- **Smaller install:** 15–40 MB installers instead of 146–925 MB.
- **Faster dictation:** release-to-paste in a few hundred ms, because finished speech segments are decoded while the key is still held.
- **More Linux desktops:** works on GNOME, KDE, Hyprland, Sway and X11 without the hyprctl hacks.
- **A dictation loop that learns from your corrections.**
- **Same Meeting Mode, settings, history and model picker.**

The framework was chosen by the user on 2026-12-24 from the research shortlist. Today's target, also the user's choice, is the full app verified live on this Linux machine. macOS and Windows code compiles in CI but stays untested. Signing and the public release come after.

Companion files:
- `CONTRACTS.md`: the data shapes, reducer table, commands, events and schema. Every wave codes against it.
- `research/01`–`07`: evidence, with a source and date on each claim.
- `/data/voiceflow-v2/spikes/stt-spike`: the measured STT baseline.

## Measured baselines (this machine: Ryzen 7 6800HS, 16 threads, 14 GB RAM, RTX 3060 Laptop, Hyprland 0.56.2, NVIDIA 615.78)

| Metric | Value | Source |
|---|---|---|
| v1 Linux AppImage / tar.gz | 868 / 925 MiB | research 01 §4, measured |
| v1 Windows installer | 146 MB | research 06, measured |
| Handy installers | 15 MB dmg, 16 MB exe, 33 MB deb, 108 MB AppImage | research 06, gh api |
| Cohere Nano Q4_K_M, 11 s clip, CPU, `transcribe-cpp` 0.6.0 | encode 567 / 912 / 981 ms, process total 0.87–1.84 s incl. load (n=3) | `/data/voiceflow-v2/spikes/stt-spike`, measured today |
| Same, transcript | "And so, my fellow Americans, ask not what your country can do for you, ask what you can do for your country." (exact) | measured |
| v1 release-to-paste | median ≤ 1 s, p90 ≤ 1 s (tiny on CUDA, 1 s log resolution, n=56) | research 01, measured from log |

## Prerequisites (operator, before W0)

- [ ] `sudo pacman -S --needed gtk-layer-shell vulkan-headers`. `gtk-layer-shell` is needed for the overlay on Hyprland/KDE/Sway. `vulkan-headers` is needed for the GPU build: without it, `transcribe-cpp` with feature `vulkan` fails at CMake (`Could NOT find Vulkan (missing: Vulkan_INCLUDE_DIR)`, measured). If it is skipped, today's build is CPU-only and the Vulkan gate below is marked NOT VERIFIED.
- [ ] Plan approved.

## Delivery order and dependency graph

```
W0  foundation (1 worker, serial) ─────────────────────────────────────────┐
     U0.1 subtract v1  ->  U0.2 workspace + vf-core  ->  U0.3 app skeleton  ->  U0.4 gates
                                                                            │
W1  modules (10 workers in parallel, each branches from the W0 tip, none reads another's work)
     audio   stt   input   output   platform   text   llm   store   meetings   ui
                                                                            │  lead merges all ten
W2  integration (1 worker): runtime actor, commands, windows, tray, CLI, e2e script
                                                                            │
W3  proof (4 workers in parallel): e2e + perf matrix | packaging sizes | /no-comments | cross-OS CI
                                                                            │
     PR v2 -> main, ready for review. Merge waits for the operator.
```

Rules that make the waves independent:
- Each W1 worker owns exactly one directory (`crates/vf-<name>/` or `app/src/`) and writes nowhere else. That includes its crate's `Cargo.toml`: it may add dependencies there. It must not touch `vf-core`, the workspace `Cargo.toml`, `app/src-tauri`, or another crate. A needed contract change is reported, not made.
- Each W1 worker tests against the vf-core traits with its own fakes. No W1 crate depends on another W1 crate (CONTRACTS §2).
- Each worker has its own git worktree at `/data/voiceflow-v2/wt/<name>` on branch `v2-<name>`. It also has its own `CARGO_TARGET_DIR=/data/voiceflow-v2/target/<name>` and `CARGO_BUILD_JOBS=3`, so ten builds fit in 16 threads and 14 GB.
- The lead merges W1 branches into `v2` in any order. Conflicts can only arise in `Cargo.lock`, and the lead resolves them by regenerating it.

Time budget, starting from kickoff at about 14:55:

| Wave | Duration | Lands by |
|---|---|---|
| W0 | ~45 min | 15:40 |
| W1 | ~60 min | 16:45 |
| W2 | ~35 min | 17:20 |
| W3 | ~25 min | 17:45 |

The 5 pm cut lands inside W2, so the honest promise is the dictation loop verified on Linux at about 17:20 and the full set at about 17:45. If W1 slips, W2 wires the dictation path first and Meeting Mode second, so the cut line falls on meetings, not on the core loop.

---

## W0: foundation (1 worker, serial; the critical path)

### U0.1 Subtract v1
- [ ] Depends on: prerequisites.
- [ ] Creates a git worktree of `/home/infiniv/Work/Project/VoiceFlow` at `/data/voiceflow-v2/repo` on new branch `v2` from `main`. The operator's uncommitted changes on main stay untouched.
- [ ] Edits: deletes every tracked v1 file except `LICENSE`, `README.md`, `CONTRIBUTING.md`, `media/`, `public/*logo*`, `public/favicon*`, `docs/adr/`, `.gitignore`. Moves `/data/voiceflow-v2/planning/` to `docs/v2/`.
- [ ] Builds: commit `refactor!: remove v1 Pyloid app`.
- [ ] Result: the repo holds only the keep list and `docs/v2/`.
- [ ] Verification: `git ls-files | grep -E "src-pyloid|pyproject|VoiceFlow.spec"` is empty.

### U0.2 Workspace and vf-core
- [ ] Depends on: U0.1.
- [ ] Edits: root `Cargo.toml` and `crates/*/` (all ten crates).
- [ ] Builds:
  - `vf-core`, complete: every type in CONTRACTS §3, `Settings::default` + `validate`, `Chord` parse/display/normalize, and the reducer `step` from CONTRACTS §4.
  - Each other crate: `lib.rs` with its public API from CONTRACTS as signatures whose bodies are `todo!()`, plus the dependencies research 03 §8 pins, so W1 starts from a compiling crate.
  - `vf-stt` uses `transcribe-cpp = { version = "0.6.0", default-features = false, features = ["vulkan"] }` on Linux/Windows and `["metal"]` on macOS aarch64. It is CPU-only if the Vulkan headers are missing.
- [ ] Result: `cargo check --workspace` passes.
- [ ] Unit: `cargo test -p vf-core` covers every row of the reducer table, plus: stale-session events are ignored; the settings JSON round-trips with every field changed from its default (R50); duplicate chords are rejected.
- [ ] Live: none (pure crate).
- [ ] Perf: none.

### U0.3 Tauri app skeleton
- [ ] Depends on: U0.2.
- [ ] Edits: `app/` (package.json, vite.config.ts, index.html, overlay.html, `src/main.tsx` placeholder, `src/overlay/main.tsx` placeholder) and `app/src-tauri/`.
- [ ] Builds:
  - Tauri 2.13 with the plugins research 03 §8 lists.
  - Every command and event from CONTRACTS §5 declared. Command bodies return `AppError { code: "unimplemented" }`.
  - tauri-specta export to `app/src/lib/bindings.ts` through a test, `cargo test -p voiceflow export_bindings`.
  - `tauri.conf.json` with `app.windows: []`.
  - `main.rs` applies the WebKit env policy before GTK init: `WEBKIT_DMABUF_RENDERER_FORCE_SHM=1` on WebKitGTK ≥ 2.54, else `WEBKIT_DISABLE_DMABUF_RENDERER=1`, leaving the user's own values alone (research 03 §9.1).
  - A tray with Open and Quit.
  - CLI parsing for the subcommands in CONTRACTS §1, with `stt-worker` dispatching to `vf_stt::worker_main()`.
- [ ] Result: `pnpm tauri dev` shows a tray icon. "Open" creates the dashboard window with the placeholder page; closing it destroys the window.
- [ ] Live: on this Hyprland + NVIDIA session, the dashboard renders (not blank) three times in a row. Measure: `ps -o rss` of the WebKit processes with the dashboard open, then closed. Pass: the WebKitWebProcess exits within 5 s of closing.
- [ ] Perf: idle RSS with no window open, main process only. Record the number; no gate yet.

### U0.4 Gates
- [ ] Depends on: U0.3.
- [ ] Edits: `scripts/check.sh`, `.github/workflows/ci.yml`, `app/eslint.config.js`, `.gitignore`.
- [ ] Builds:
  - `scripts/check.sh` runs `cargo fmt --check`, `cargo clippy --workspace -- -D warnings`, `cargo test --workspace`, then `cargo test -p voiceflow export_bindings && git diff --exit-code app/src/lib/bindings.ts` (bindings can't drift), then `pnpm -C app typecheck lint build`.
  - CI matrix: ubuntu-24.04, macos-15, windows-2025 run `scripts/check.sh` with STT CPU-only.
- [ ] Result: `scripts/check.sh` exits 0 locally.
- [ ] Verification: break a binding on purpose, confirm the check fails, revert.
- [ ] W0 hands off: tip SHA of `v2`, pushed to `origin/v2` so CI runs on all three OSes from now on.

---

## W1: modules (10 workers in parallel)

Every W1 section has the same shape. Each worker:
- branches `v2-<name>` from the W0 tip SHA;
- owns one directory;
- proves its unit, live and perf boxes;
- opens no PR. It reports `PASS | ISSUES | BLOCKED` with its branch, tip SHA and evidence.

Live checks run on this machine's real Hyprland session.

### U1.audio (`crates/vf-audio/`)
- [ ] Builds:
  - cpal 0.18 (PipeWire host, then Pulse, then ALSA). `MicSource: CaptureSource` stays open with a 500 ms pre-roll ring; resamples to 16 kHz mono f32 with rubato.
  - `LevelMeter` at ≤ 30 Hz; `list_devices()` with stable `DeviceKey` and hotplug notification.
  - `LoopbackSource: CaptureSource`: Linux PipeWire `stream.capture.sink=true` on the default sink, with no `parec` (R38). Windows WASAPI loopback at the device mix format, downmixed (research 05). macOS Core Audio process tap, compile-only.
  - `WavWriter`: mono or stereo PCM16, header rewritten every 2 s so a crash leaves a playable file (R37).
- [ ] Unit: resampler (48 kHz stereo sine → 16 kHz mono keeps frequency within 1%), pre-roll replay order, WavWriter crash-safety (kill mid-write, file parses), level throttle ≤ 30 Hz.
- [ ] Live: `cargo run -p vf-audio --example record -- 3` writes a 3 s mic WAV with RMS > 0. `--example loopback -- 3` while `pw-play /data/voiceflow-v2/spikes/models/jfk.wav` plays: the WAV correlates with jfk.wav above 0.5.
- [ ] Perf: time from `start()` to the first chunk ≤ 50 ms (R1); CPU while idle-open ≤ 1% of one core over 60 s.

### U1.stt (`crates/vf-stt/`)
- [ ] Builds:
  - `Supervisor: SpeechEngine`: spawns `current_exe() stt-worker`, speaks the postcard protocol, restarts on crash, and after a GPU fault restarts with `ComputePref::Cpu`.
  - `worker_main()`: transcribe.cpp session; Silero VAD from transcribe.cpp cuts finished segments during `push`; `finish` decodes only the tail; `transcribe_file` with progress and channel select.
  - `catalog`: generated by `scripts/gen-catalog.rs` (lives in the crate) from the Hugging Face API, with sizes and sha256, and checked in as `catalog.json`.
  - `Downloader`: resumable HTTP Range, sha256 verify, atomic rename, progress at ≤ 10 Hz, cancel, a mirror fallback, and `import_model_file`.
- [ ] Unit: protocol round-trip; supervisor restart after the worker is killed; downloader resume after a truncated file; checksum mismatch deletes the partial.
- [ ] Live: `cargo run -p vf-stt --example dictate -- /data/voiceflow-v2/spikes/models/jfk.wav` feeds jfk.wav in 100 ms pushes in real time, then calls finish. Pass: the transcript matches the spike's (normalized), and `tail_ms` is printed.
- [ ] Perf: probe = the `dictate` example, n=10, CPU and Vulkan. Gates:
  - `tail_ms` p50 ≤ 400 ms on CPU. Baseline: the 11 s clip decoded whole after release takes 567–981 ms.
  - `tail_ms` p50 ≤ 200 ms on Vulkan.
  - Model load ≤ 3 s (R63).
  - If Vulkan is unavailable, mark the Vulkan gate NOT VERIFIED.

### U1.input (`crates/vf-input/`)
- [ ] Builds:
  - Backends behind one `start(caps, pref, bindings, tx) -> HotkeyHandle`:
    - `handy-keys` (evdev on Linux, event tap on macOS with listen-only Input Monitoring, low-level hook on Windows)
    - GlobalShortcuts portal via `ashpd` (Activated → Pressed, Deactivated → Released)
    - X11 XInput2
  - `compositor_snippet(compositor, bindings, exe)`: Hyprland `bind`/`bindr`, Sway `bindsym` + `--release`, niri, i3.
  - A stuck-key watchdog: a Hold press with no release for 2 s past the physical release re-arms (R10).
- [ ] Unit: chord parsing for 30 strings; snippet golden files per compositor; watchdog with a fake clock.
- [ ] Live: register the portal shortcut on this Hyprland session with `--example listen`. Print the binding the portal returns and the bind line the user must add. If the evdev devices are unreadable here (they are, research 04), report evdev NOT VERIFIED on this machine.
- [ ] Perf: none.

### U1.output (`crates/vf-output/`)
- [ ] Builds:
  - `Output::deliver(text, app) -> Delivery`, following research 04 §2.2:
    - set CLIPBOARD and PRIMARY, sensitive;
    - wait for modifiers to be released (150 ms grace);
    - send the paste chord through the first working injector: RemoteDesktop+libei, in-process `zwp_virtual_keyboard_v1`, uinput, XTest, then the `wtype` binary as a last resort;
    - restore the previous clipboard after the target reads it (cap 1.5 s).
  - `focused_app()` via wlr-foreign-toplevel or X11 `WM_CLASS`.
  - macOS: session-level Cmd+V. Windows: SendInput, and detect an elevated foreground window → `Copied`.
  - Never sends Enter (R17).
- [ ] Unit: chord resolution per app override; the restore-clipboard timer with a fake clipboard.
- [ ] Live: start `foot -e sh -c 'cat > /tmp/vf-out.txt'`, focus it with `hyprctl dispatch focuswindow`, then `cargo run -p vf-output --example deliver -- "héllo wörld — 東京 ✓"`, then send EOF. Pass: the file holds exactly that string and no newline was submitted. Repeat in a GTK text field such as `gnome-text-editor`, if installed. The clipboard after 2 s equals what it was before.
- [ ] Perf: `deliver` p50 ≤ 80 ms excluding the 150 ms grace, n=20.

### U1.platform (`crates/vf-platform/`)
- [ ] Builds:
  - `probe() -> Capabilities`: the seven probe steps of research 04 §2.1, under 50 ms, no prompts.
  - `report(&caps, &settings) -> CapabilityReport`, with a concrete `Fix` per missing row.
  - `doctor_json()`.
  - `linux_env::apply()`: the WebKit policy, moved here from U0.3 with the same behavior.
  - `overlay::style_linux(gtk::ApplicationWindow, monitor_under_cursor)`: layer-shell on the overlay layer with `KeyboardMode::None`, anchor bottom plus margin 100, an empty input region, and `set_size_request` then `resize(1,1)` (research 03 §9.5–7).
  - `overlay::style_macos(ns_window)` as a non-activating panel at all levels; `overlay::style_windows(hwnd)` with `WS_EX_NOACTIVATE | WS_EX_TOPMOST | WS_EX_TRANSPARENT`. Both compile-only here.
- [ ] Unit: `report` golden output for faked Capabilities of GNOME, KDE, Hyprland, Sway and X11.
- [ ] Live: `cargo run -p vf-platform --example doctor` on this machine. Pass: it agrees with the facts research 04 verified (layer-shell v5 yes, virtual-keyboard yes, data-control yes, GlobalShortcuts yes, RemoteDesktop no, evdev unreadable, uinput writable, SNI host yes).
- [ ] Perf: `probe()` ≤ 50 ms p50, n=10.

### U1.text (`crates/vf-text/`)
- [ ] Builds:
  - `rules::apply(text, &Text)`: fillers, spoken punctuation ("comma", "new line"), "scratch that", spacing.
  - `replace::apply(text, rules, app, phase)`: whole-word case-insensitive, plus fuzzy Levenshtein with a phonetic key.
  - `vocab::select(entries, app, 50)`.
  - `learn::align(pasted, fin) -> Vec<EditOp>`: word-level alignment.
  - `learn::observe(...)`: candidate/active promotion per CONTRACTS §3.8.
  - `metrics::{edit_rate, zero_edit_rate, repeat_error_rate}`.
- [ ] Unit: a table of 40 cases for rules and replacements; aligner cases from research 07 §3 ("cooper net ease" → "Kubernetes"); the promotion threshold; and that rules applied after the LLM restore a learned spelling.
- [ ] Live: none (pure crate).
- [ ] Perf: rules plus replacements on 1,000 words with 500 active rules ≤ 5 ms.

### U1.llm (`crates/vf-llm/`)
- [ ] Builds:
  - `OpenAiCompatible: TextGenerator` and `Anthropic: TextGenerator`, both on reqwest with timeouts.
  - Presets from CONTRACTS §3.7, `list_models(provider)`.
  - `cleanup(text, ctx) -> Result<String>` with a validator that rejects output whose word count differs by more than 40% or that adds content not present in the input.
  - `summarize(transcript, prompt)` map-reduce over 12k-token chunks; `title(transcript)`.
  - `secrets` on the `keyring` crate, falling back to a 0600 file only when no keyring exists.
  - `probe_latency(provider)`.
  - For Anthropic, read the Messages API shape from the `claude-api` skill, not from memory.
- [ ] Unit: request bodies (golden JSON) for both kinds; validator accept and reject cases; map-reduce chunking. All against a local mock HTTP server, never a real key.
- [ ] Live: if `ollama` is running on this machine, run cleanup against it with any installed model. Otherwise NOT VERIFIED.
- [ ] Perf: none (network-bound; probed in-app).

### U1.store (`crates/vf-store/`)
- [ ] Builds:
  - The schema from CONTRACTS §6, with migrations keyed on `user_version`.
  - Repos for settings, dictations (FTS search, retention, stats), dictionary, rules, corrections, providers, recordings and segments.
  - `import_v1(path)`, per CONTRACTS §6.
- [ ] Unit: every repo round-trips; FTS search on 50k synthetic rows returns in under 100 ms (R46); retention deletes the right rows and their audio; a v1 import from a fixture DB built from v1's schema produces the expected rows and never writes to the source (check mtime and hash).
- [ ] Live: `cargo run -p vf-store --example import-v1 -- ~/.VoiceFlow/VoiceFlow.db` into a temp `VOICEFLOW_DATA_DIR`. Pass: the row counts match research 01 §3a (history 5, recordings 46, segments 11,007), and the sha256 of the v1 file is unchanged.
- [ ] Perf: the FTS gate above.

### U1.meetings (`crates/vf-meetings/`)
- [ ] Builds:
  - `Recorder::start(mic: Option<Box<dyn CaptureSource>>, loopback: Option<Box<dyn CaptureSource>>, path)`, with pause and resume on a monotonic clock, interleaving L = mic and R = loopback with drift correction, writing through its own crash-safe WAV writer. The crate can't depend on vf-audio, so it carries a 40-line PCM16 writer.
  - `recover(dir, store_rows)`.
  - `JobQueue` (one job at a time, cancel, progress) calling `SpeechEngine::transcribe_file` per channel and `TextGenerator` for the summary and title.
  - `merge_channels(left, right) -> Vec<MeetingSegment>` with Me/Them.
  - `export(recording, segments, ExportFormat)` for TXT, MD, SRT and JSON.
- [ ] Unit: a 2 h simulated recording with pause/resume, fake sources and a fake clock has `duration_ms` within 1 s of wall time minus pauses, and channels aligned within 50 ms (R35); recovery of a truncated WAV; SRT golden file; the merge orders segments by time.
- [ ] Live: none at crate level. W2 runs it with real sources.
- [ ] Perf: none.

### U1.ui (`app/src/`)
- [ ] Builds the frontend against `app/src/lib/bindings.ts` from W0, plus a dev-only mock transport (`VITE_MOCK=1`) so it runs in a plain browser.
  - **Overlay entry:** a pill with a 5-bar canvas meter at 30 Hz, partial text, Copied and Failed states. Motion and tokens from research 01 §7. `prefers-reduced-motion` respected.
  - **Dashboard routes:**
    - Home: history list with search, an inline edit that calls `history_edit` and toasts what was learned, and an "edits per 100 words" card.
    - Dictionary: active, candidates and the auto-learned tab with undo.
    - Meetings: list, recorder with a big timer and L/R meters, detail with player, transcript (click a segment to seek), summary and export.
    - Models: catalog, download progress, delete and import.
    - Settings: every `Settings` field, generated from one field table so none can be missed (R50).
    - System check: `CapabilityReport` rows with Fix actions and a copy button for snippets.
    - Onboarding: Welcome, Mic test, Model (download starts here, in the background), Hotkey test, Done.
  - Fonts bundled locally, never from a CDN (R67). Clash Display only if its licence allows embedding; otherwise use an OFL display face.
- [ ] Unit: `pnpm -C app typecheck lint build`, plus a vitest per route that renders with mock data.
- [ ] Live: `VITE_MOCK=1 pnpm -C app dev`, then open each route in the browser preview and screenshot it, light and dark. The operator reviews the screenshots before W2 merges (interaction change → review-gated).
- [ ] Perf: overlay bundle ≤ 60 KB gzipped; dashboard initial JS ≤ 250 KB gzipped.

---

## W2: integration (1 worker)

### U2.runtime (`app/src-tauri/`, plus `scripts/e2e-linux.sh`)
- [ ] Depends on: all ten W1 branches merged into `v2` by the lead, with `scripts/check.sh` green on the merge.
- [ ] Builds:
  - The runtime actor (the sole owner of `Phase`), running Effects with the real crates.
  - The startup sequence:
    1. probe
    2. load settings
    3. v1 import, once
    4. spawn the STT worker and load the selected model in the background
    5. start hotkeys
    6. tray
  - Every command body and every event emitter.
  - Window lifecycle: the dashboard is created on open and destroyed on close; the overlay is created on first use and destroyed after 30 s idle.
  - Single-instance argv forwarding for `voiceflow ptt ...`; autostart through `tauri-plugin-autostart` (R68); updater config with no endpoint yet.
  - The `e2e` cargo feature that wires `--audio-file`.
- [ ] Result: the app runs as a daily driver on this machine.
- [ ] Live (`scripts/e2e-linux.sh`, a real Hyprland session):
  1. Build with `--features e2e`, launch the app, then open `foot -e sh -c 'cat > /tmp/vf-e2e.txt'` and focus it.
  2. Run `voiceflow ptt start --audio-file /data/voiceflow-v2/spikes/models/jfk.wav`, wait 11 s, run `voiceflow ptt stop`.
     Pass: the file contains the JFK sentence (normalized), the overlay was mapped as a layer surface during the session (`hyprctl layers -j`), focus never left foot (`hyprctl activewindow -j` before and after), and `dictations` has one row with timings.
  3. Edit that history row through the command (replace "Americans" with "Amerikans"), then dictate again.
     Pass: the second paste contains "Amerikans". The learning loop works end to end.
  4. Meeting: start with mic plus loopback while `pw-play` plays jfk.wav, stop after 15 s, transcribe.
     Pass: a stereo WAV exists, R-channel segments contain the sentence and are labelled Them.
- [ ] Perf: from the 20-run matrix in U3.e2e.

---

## W3: proof (4 workers in parallel, all start from the same `v2` SHA)

### U3.e2e: matrix and perf
- [ ] Runs `scripts/e2e-linux.sh` 20 times, CPU and Vulkan.
- [ ] Gates:

| Metric | Probe | Fail if |
|---|---|---|
| Release-to-paste p50 / p95 | `t_tail_ms + t_rules_ms + t_paste_ms` from `dictations` | p50 > 600 ms or p95 > 1,200 ms on CPU (v1: median ≤ 1 s on CUDA) |
| Idle RSS, windows closed, model loaded | main + worker RSS | > 250 MB (R64) |
| Cold start to tray-ready | timestamps from the log | > 1.5 s (R63) |
| RSS growth over 100 dictations | — | > 50 MB (R5) |
| Flakiness | 20 runs | any failure |

### U3.package: install artifacts
- [ ] Runs `pnpm -C app tauri build --bundles deb,rpm,appimage` with `bundleMediaFramework: false` unless WAV playback needs it (research 03 §9.12).
- [ ] Records the sizes. Fail if the AppImage is > 120 MB (R62) or the deb is > 40 MB.
- [ ] Runs the AppImage on this machine without libfuse2 installed system-wide, and runs `voiceflow doctor` from it.

### U3.comments
- [ ] Runs `/no-comments` over `main...v2`, then deslop. Fixes what it accepts in place.

### U3.cross-os
- [ ] Pushes `v2` and requires CI green on ubuntu-24.04, macos-15 and windows-2025 (compile + unit tests).
- [ ] Records the run URL. macOS and Windows behavior stays NOT VERIFIED live.

### Hand-back
- [ ] The PR `v2` → `main` is opened ready for review, with the W3 numbers in the body. It is not merged.
- [ ] Operator smoke test (needs a human, about 5 min):
  1. Real mic and real hold hotkey in Firefox, a terminal and Discord.
  2. Add the generated Hyprland bind lines.
  3. Use the overlay on the second monitor.
  4. Run a 1-minute real meeting.

## Out of scope for v2.0.0 (and why)
- **Signing and notarization, plus the public release:** blocked on an Apple Developer account and a Windows signing route (research 05/06: Azure Artifact Signing is US/Canada-only for individuals; SignPath Foundation is the open-source fallback).
- **Local bundled LLM:** Ollama and LM Studio already cover local models through the OpenAI-compatible provider; bundling llama.cpp is v2.1.
- **Passive correction observation via accessibility APIs:** v2.1, opt-in (research 07 §3a).
- **Multi-speaker diarization of the loopback channel:** v2.1 (Nemotron-3-Diarization, 104 MB).
- **Flatpak:** v2.1 (research 04 §1.8: the sandbox loses most injection methods on tiling compositors).
- **The GNOME Wayland overlay:** it needs an XWayland overlay process, so for v2.0.0 GNOME is a documented limitation, with the tray and sound cue as fallback.

## What stays unproven after today
- Every macOS and Windows behavior beyond compiling (hotkeys, paste, overlay, permissions, loopback).
- GNOME, KDE and Sway live behavior. Only Hyprland is available here.
- Real-microphone accuracy. The e2e loop uses a WAV file, so the human smoke test covers it.
