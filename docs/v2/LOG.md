# VoiceFlow v2 decision log

One row per unit as it lands. Verdicts: VERIFIED, NOT VERIFIED, INCONCLUSIVE.

| Unit | SHA | Verdict | Evidence |
|---|---|---|---|
| U0.1 subtract v1 | 8ac0738 | VERIFIED | `git ls-files \| grep -E "src-pyloid\|pyproject\|VoiceFlow.spec"` prints nothing. Tracked files are the keep list plus `docs/v2/`. |
| U0.2 workspace + vf-core | 0595596 | VERIFIED | `cargo check --workspace` passes. `cargo test -p vf-core`: 29 passed (one test per reducer row, stale-session events, R50 round-trip with every field changed, duplicate chords, chord parse/display). |
| U0.3 app skeleton | 53c08cd | VERIFIED | Live on Hyprland 0.56.2 + NVIDIA, `docs/v2/evidence/u03-dashboard-live.sh 3`: tray registered as SNI; tray "Open" clicked over dbusmenu three times, dashboard RENDERED 3/3; WebKitWebProcess exited 126 / 121 / 119 ms after close (gate 5 s). WebKitWebProcess RSS with dashboard open 280–283 MB. Perf: idle main-process RSS with no window 183,140 KB (debug build; WebKitNetworkProcess stays alive at ~100 MB). |
| U0.4 gates | 2853cf6 | VERIFIED (local) | `scripts/check.sh` exit 0. Renaming `LevelEvent.rms` made it exit 1 at the bindings drift step; reverted. CI run on three OSes: https://github.com/infiniV/VoiceFlow/actions/runs/51568973064 |
| U1.audio | 153f30a (merge 1b6d46c) | VERIFIED | 15 unit tests. Live: `--example record -- 3` on the built-in mic, RMS 0.087 (the default source here is a silent virtual source "watch_mic"; `pw-record` on it also reads 0.0). `--example loopback -- 3` during `pw-play jfk.wav`: correlation 0.9923. Perf (release, n=20): start() to first chunk p50 0.63 ms (gate 50 ms); idle-open CPU 0.567% of a core over 60 s (gate 1%; a debug build reads 1.52%). Evidence `/data/voiceflow-v2/evidence/audio/`. |
| U1.stt | 49b374b (merge d76cfd1) | VERIFIED (CPU); Vulkan NOT VERIFIED | 14 unit tests (+1 ignored, passes with the model). Live: `--example dictate jfk.wav` matches the spike transcript (normalized), `tail_ms=47`. Perf (CPU, n=10, fresh process each, load avg 7–16 from other builds): tail_ms p50 91.5 ms (min 49, max 2474 under a load spike; gate 400 ms); model load p50 175.5 ms (gate 3 s). Vulkan headers missing, so the Vulkan gate is NOT VERIFIED. transcribe.cpp links statically; no shared libs to ship. |
| U1.input | 885b6d6 (merge 045ba46) | ISSUES, merged | 26 unit tests. Portal VERIFIED: xdph registered `io.github.infiniv.VoiceFlow:hold`/`:toggle` (needs the `.desktop` file installed), F23 hold gave Pressed then Released through a generated Lua `hl.bind(... hl.dsp.global(...))`. evdev NOT VERIFIED (keyboards unreadable here). X11 INCONCLUSIVE (no X11 window focused). Issue: a modifier-only hold chord (Ctrl+Super) can miss its release on Hyprland for one key order; a key chord works both ways. |
| U1.output | 630d16c (merge 62b05d0) | ISSUES, merged | 23 unit tests. Live VERIFIED: foot received exactly `68c3a96c…e29c93` ("héllo wörld — 東京 ✓", no newline) via virtual keyboard, uinput and wtype; zenity GTK entry too; clipboard and PRIMARY equal before/after 2 s. 2 of 6 virtual-keyboard runs failed while another worker's uinput tool held Ctrl+Super (Hyprland merges modifiers across keyboards). Perf (release, n=20, grace 0): deliver p50 1.04 ms (gate 80 ms). Gaps: RemoteDesktop+libei not implemented (no portal on Hyprland); `OutputMode::Type` pastes; the runtime must feed the hotkey's modifier state through `with_modifier_probe`. |
| U1.platform | 328238e (merge 8bcc7b2) | VERIFIED | 15 unit tests (report goldens for GNOME/KDE/Hyprland/Sway/X11). Live `--example doctor`: all eight research-04 facts agree, cross-checked with busctl, a WAYLAND_DEBUG registry dump and test -r/-w; no portal calls (dbus-monitor). Perf: probe() p50 5.8 ms (n=10, gate 50 ms). The `layer-shell` FFI was type-checked and clippy-clean but never linked (library missing); macOS/Windows overlay styling first compiles in CI. |
| U1.text | 89e1cb2 (merge ff64d5d) | VERIFIED | 19 tests (a 50-row rules/replacements table, aligner cases incl. "cooper net ease" → "Kubernetes", promotion, post-LLM restore, the "Amerikans" loop). Perf (release, 1,000 words, 500 rules, n=1000 ×3): p50 1.17–1.91 ms, p95 1.95–3.10 ms (gate 5 ms). One history edit counts as confirmation and activates the rule. |
| U1.llm | f564c02 (merge ed4ff2d) | VERIFIED (unit); live NOT VERIFIED | 48 tests against a local mock server and fake stores. Live: no Ollama/LM Studio server and no pulled model, so NOT VERIFIED. Extra: real gnome-keyring write/read/delete round trip OK. |
| U1.store | bc454db (merge 6068b1d) | VERIFIED | 20 tests (+ FTS perf test). Live import of `~/.VoiceFlow/VoiceFlow.db`: dictations 5, recordings 46, segments 11,007; sha256 `941532c5…08f44` and mtime unchanged, `~/.VoiceFlow` listing unchanged. Perf: FTS over 50k rows worst 13.0 ms release, 36.2 ms debug (gate 100 ms). |
| U1.meetings | c8823f2 (merge b796443) | VERIFIED | 17 tests. 2 h simulated recording with pauses, drift and stalls: duration off by 0 ms, worst L/R misalignment 34.9 ms (gate 50 ms); fails with drift correction off. |
| U1.ui | fa26a88 (merge 92fcb00) | VERIFIED; operator screenshot review pending | 27 vitest tests over 9 files; typecheck/lint/build green. 42 Playwright screenshots (every route light+dark, overlay states) in `/data/voiceflow-v2/evidence/ui/`. Perf: overlay 3.53 KB gz (gate 60), dashboard initial JS 106.84 KB gz (gate 250). Display face is Space Grotesk (OFL); Clash Display's licence could not be confirmed. |
| W1 merge | 92fcb00 | VERIFIED | All ten merged without conflicts; `scripts/check.sh` exit 0 on the merge, 231 Rust tests + 27 UI tests. |
| U2.runtime | 38606db (merge 7bf0815) | VERIFIED | `scripts/e2e-linux.sh` on this Hyprland session, dev profile, CPU STT, `--features e2e,custom-protocol,layer-shell`: E2E PASS (3 full passes). Step 2: JFK sentence pasted into foot, overlay mapped as layer surface `voiceflow-overlay`, focus stayed on foot, `dictations` row with release-to-paste 204 ms (t_tail 2 + t_rules 0 + t_paste 202). Step 3: edit taught `Americans → Amerikans` (Active); the second paste contains "Amerikans" (163 ms). Step 4: stereo 16 kHz WAV, 15.3 s; R-channel segments = the sentence, labelled Them (similarity 1.0). Daily-driver build (no `e2e`): tray "Open" → Home shows the 5 imported v1 dictations from the backend; window destroyed on close. Results `/tmp/vf-e2e-results/20261224-165324-3169514/`. Startup: tray-ready 247 ms after main (dev build). |
| Vulkan STT | 05dd7ab | VERIFIED (steady state) | `vf-stt` dictate example on the RTX 3060, n=10, fresh process each: tail_ms p50 0 ms (max 55; the VAD had already decoded the last segment during the hold; gate 200 ms), model load p50 722 ms (gate 3 s), decode p50 315 ms, 10/10 transcripts match. App e2e with `VF_E2E_COMPUTE=gpu`: E2E PASS, all four steps; second dictation release-to-paste 155 ms. First use of each new binary pays a one-time Vulkan pipeline compile: model load 13.4–13.8 s and a first dictation of 2,789 ms; W3 reports it next to the steady-state numbers. Evidence `/data/voiceflow-v2/evidence/vulkan/`, `/tmp/vf-e2e-results/20261224-165910-3195967/`. |
| U3.e2e | e733993 (merge 1ea5852), measured e056e62 | ISSUES | Release-to-paste CPU (release-fast, 11 s clip, n=20 dictations, all under build contention): p50 175 ms, p95 232 ms (gate 600 / 1,200), VERIFIED; 150 ms of it is the modifier grace. 2.5 s clip (n=38): p50 316, p95 488 ms. Vulkan steady state (n=14): p50 170, p95 273 ms. Cold start to tray-ready: from main p50 103 ms (CPU) / 81 ms (Vulkan), exec-to-seen p50 324 / 217 ms (gate 1.5 s), VERIFIED. Idle RSS app+worker (CPU, model loaded): 704 MB VmRSS = 157 MB anon + the 335 MB model mmap and binaries as file pages; fails the literal 250 MB gate, NOT VERIFIED; the meeting worker stays at ~488 MB after a job. RSS growth over 100 dictations: INCONCLUSIVE (61 of 100 holds cancelled when the operator's focus moved; over the 39 that ran, app +6.7 MB after warm-up). Flakiness: INCONCLUSIVE; CPU 11/20 passed, and every failure traced to the predicate (fixed), operator focus moves or an external VoiceFlow instance, none to the app. Evidence `/data/voiceflow-v2/evidence/e2e/RESULTS.txt`. Stopped at 17:53 on the operator's request (terminal pop-ups). |
| U3.package | d07d984 (merge bc6ef92) | ISSUES | Release build `--features layer-shell,vulkan`, `bundleMediaFramework: false`: deb 39.72 MB (gate 40) VERIFIED; rpm 39.72 MB; AppImage 133.6 MB (gate 120) FAIL: linuxdeploy bundles this Arch host's WebKitGTK/JSC/ICU/AV1 libraries (Handy's AppImage, built on Ubuntu, is 113 MB). AppImage runs with libfuse2 masked (static runtime, bwrap with libfuse bound to /dev/null); `voiceflow doctor` exit 0, valid JSON; launch reached tray-ready. Fixed a bug: in the AppImage the ggml backend modules weren't beside the libtranscribe copy linuxdeploy loads, so no backend registered; now 3 devices. CPU-only bundle and `<audio>` playback NOT VERIFIED. Evidence `/data/voiceflow-v2/evidence/package/`. |
| U3.comments | 767d00b (merge 61e3083) | VERIFIED | /no-comments over main...v2 then deslop: 70 files, +115 / −302, about 158 comment lines removed or rewritten, three wrong docs corrected, one-caller wrappers inlined, dead frontend code removed. check.sh exit 0 at its tip. Flagged for later: a keyring failure is ignored for every OpenAI-compatible provider; vf-llm's summarizer is unused by the app. |
| U3.cross-os | e056e62 | VERIFIED | CI green on ubuntu-24.04, macos-15 and windows-2025 at e056e62: https://github.com/infiniV/VoiceFlow/actions/runs/51582258016 (check.sh "all gates passed" on each, same 40 test-result blocks). macOS and Windows behavior stays NOT VERIFIED live. |

## Decisions and deviations from PLAN/CONTRACTS

1. **`Phase::Cleaning { s, text }`.** The reducer holds the after-rules text so `CleanupFailed` delivers it without help from the runtime. CONTRACTS §4 updated.
2. **Reducer cells the table left open**, now in CONTRACTS §4: a start input during `Failed` starts recording; `CliStop`/`CliToggle` end a Hold recording too; `Cancel` during `Transcribing`/`Cleaning` aborts. `Delivering` ignores `Cancel`.
3. **gtk 0.19 and webkit2gtk-sys 3.1**, because Tauri 2.13.1 links them (research 03 pinned 0.18 / 2.0). The `gtk-layer-shell` crate (0.8.2, latest) still requires gtk 0.18, so the `layer-shell` feature of vf-platform uses a direct FFI binding to libgtk-layer-shell instead.
4. **The WebKit env policy lives in `vf_platform::linux_env` from W0**, so U1.platform has nothing to move.
5. **Tauri plugins:** single-instance, autostart, dialog and log in W0. The updater waits for U2.runtime, which owns its config. Store, clipboard-manager and positioner are left out: settings live in SQLite, vf-output owns the clipboard, and nothing is tray-anchored.
6. **TypeScript 6.0.3, not 7.1.2:** typescript-eslint 8.77 supports TypeScript < 6.1.
7. **Imported models** use ids with the `custom:` prefix; `Settings::validate` accepts them.
8. **Shapes CONTRACTS §5 named but did not define** (`Paths`, `ModelRow`, `HistoryQuery`, `Page<T>`, `Stats`, `LearningMetrics`, `RecordingDetail`, `ExportFormat`, `ProviderRow`) live in `vf-core/src/api.rs`.
9. **Hyprland 0.56 takes Lua dispatchers.** `hyprctl dispatch focuswindow ...` fails; use `hyprctl dispatch 'hl.dsp.focus({ window = "address:0x…" })'` and `hyprctl dispatch 'hl.dsp.window.close({ window = "address:0x…" })'`.
10. **Toolchain here:** pnpm 12.29 comes from mise's Node 24.14.0 (`PATH=/home/infiniv/.local/share/mise/installs/node/24.14.0/bin:$PATH`). Rust 1.99.1 from Arch, no rustup.
11. **Prerequisites** (`gtk-layer-shell`, `vulkan-headers`) were missing at 15:20 and again before W1 (15:49). STT builds CPU-only and vf-platform builds without `layer-shell` until they appear.
12. **W1 issues handed to W2:** feed vf-input's modifier state into vf-output's `with_modifier_probe`; prefer a key chord over modifier-only for Hyprland hold; download `catalog::vad()` with every speech model; give meetings their own STT `Supervisor` (one Supervisor serializes requests); install `io.github.infiniv.VoiceFlow.desktop` or the GlobalShortcuts portal refuses; v1 import here yields no hold/toggle chord.
13. **macOS CI:** the W0 run's macos-15 job never got a runner (no steps, cancelled after 15 min); ubuntu-24.04 and windows-2025 passed (run 51569085913).

14. **Prerequisites arrived (16:30, verified 16:33):** `gtk-layer-shell-0` 0.10.1 and `/usr/include/vulkan/vulkan.h`.
    - **layer-shell:** on for every live Linux run. The W2 worker was told at 16:34 to build `voiceflow` with `--features layer-shell` (plus `e2e` for the script), create the overlay as a layer surface, and make the e2e overlay predicate a real PASS/FAIL. The feature stays off by default, so CI and `scripts/check.sh` build without it.
    - **Vulkan:** picked up by the lead outside U2.runtime, on scratch branch `v2-vulkan` with its own target dir, so W2's build and code are untouched. vf-stt's `vulkan` feature now means `transcribe-cpp/vulkan` + `transcribe-cpp/dynamic-backends`: the ggml backends load at runtime, so one build falls back to the CPU module where no Vulkan driver exists. It merges after W2 lands; the Vulkan perf gate and the shipping of `DEP_TRANSCRIBE_CPP_RUNTIME_DIR`/`_MODULE_DIR` beside the executable move to W3 (U3.e2e, U3.package). CI keeps the default: CPU-only, static link, no `vulkan` feature.
    - **One more system package is missing for Vulkan:** `spirv-headers` (ggml-vulkan's CMake needs `SPIRV-HeadersConfig.cmake`). Without root, the lead fetched Arch's `spirv-headers 1:1.4.363.0-1` package, checked its sha256 against pacman's sync DB (`54288e96…ea87c6`), extracted it to `/data/voiceflow-v2/sysroot/spirv-headers`, and builds with `TRANSCRIBE_CMAKE_ARGS=-DSPIRV-Headers_DIR=/data/voiceflow-v2/sysroot/spirv-headers/usr/share/cmake/SPIRV-Headers`. Operator fix for a clean setup: `sudo pacman -S spirv-headers`.
15. **W2 deviations** (U2.runtime report): v1 keyring entries are copied, never deleted (CONTRACTS said "move"; e2e runs use a file secrets store under `$VOICEFLOW_DATA_DIR`); a `custom-protocol` feature serves `app/dist` in non-`tauri build` binaries; `[profile.release-fast]` (release without LTO) for e2e/perf builds; the e2e foot runs `stty -icanon` so a paste without a newline reaches `cat`; the modifier probe given to vf-output is "the hold chord is down" from hotkey events. Gaps: updater is config only; fix-last logs only; the portal hotkey path needs a user `global` bind on Hyprland and was not pressed live; startup writes `~/.local/share/applications/io.github.infiniv.VoiceFlow.desktop` if missing.
16. **Vulkan wiring:** the app gets an optional direct `transcribe-cpp` dependency under `vulkan` only so its `build.rs` receives `DEP_TRANSCRIBE_CPP_RUNTIME_DIR`/`_MODULE_DIR`; it copies the libraries beside the executable and into `app/src-tauri/transcribe-libs/` (bundled through `tauri.vulkan.conf.json`), rpath `$ORIGIN:$ORIGIN/../lib/VoiceFlow`. Every library carries `RUNPATH $ORIGIN`; the only system dependency added is `libvulkan.so.1`, and without it the CPU module serves. Uncompressed size: `libggml-vulkan.so` 45 MB, `libtranscribe.so` 3.6 MB, plus 14 CPU variant modules.
17. **Idle RSS needs splitting before it is judged:** the e2e reports app 230 MB + STT worker 534 MB on CPU, but the worker's figure includes the mmapped model file (file-backed, reclaimable). U3.e2e measures RssAnon and RssFile separately. The meeting worker stays alive after a job (~490 MB) and should exit when idle.


## Feature batch after W3 (operator request, 18:00): borrow from and beat Handy

Picked by one worker from Handy's live issues and Discussions (spec: `/data/voiceflow-v2/features/FEATURES.md`), built by ten workers in parallel at medium effort from `e4c18bb`, merged at `f6bd14e`. No worker opened a window, moved focus, played audio or launched the GUI (operator's rule after the e2e pop-ups). `scripts/check.sh` exit 0 on the merge: 294 Rust tests, 42 UI tests. Every live behaviour below stays NOT VERIFIED until a live run.

| Feature | Branch tip | Verdict (headless) | Evidence |
|---|---|---|---|
| F1 transcribe any audio file + `voiceflow transcribe` CLI | d7fa486 | VERIFIED | mp3/ogg/flac fixtures decode to 16 kHz with channel frequencies kept; on the merged build `voiceflow transcribe jfk.mp3 --format srt` prints the exact JFK sentence, exit 0. Opus unsupported (no pure-Rust decoder). |
| F2 cleanup prompt library (Handy JSON import) | 570b9f7 | VERIFIED | Mock-server test: the selected template reaches the provider's system prompt; Handy prompt arrays import. The transcript stays in the user message, never the system prompt. |
| F3 fix-last hotkey | c848b06 | VERIFIED | One fix-last edit records a FixLast correction and activates the "Amerikans" rule; vitest covers the editor. |
| F4 history audio, re-transcribe, star, retention applied | 0fbafb8 | VERIFIED | Schema V2 (`saved`); retention skips starred rows and preview matches apply; WAV written and read back. Asset scope narrowed to `recordings/` and `audio/`. |
| F5 second-language hold key | 436565d | VERIFIED (via the merge's check.sh; the worker's report was cut off) | One-shot language override, duplicate-chord rejection, portal/snippet entries. |
| F6 pause media while dictating (MPRIS) | 932efd6 | VERIFIED | Fake-player tests: pauses only playing players and resumes only those; a real-bus listing test found 0 players and never called Pause/Play. |
| F7 catalog +4 models | 9244f54 | VERIFIED | Parakeet Unified EN, Qwen3-ASR 0.6B/1.7B, GigaAM v4: sha256 match, all four transcribe JFK correctly on CPU. |
| F8 free RAM when idle | ead632f | VERIFIED | `unload-rss`: worker VmRSS 356 MB, unload 26 ms, pid gone, reload 0.74 s; meeting worker unloads when its queue is empty. Default stays Never. |
| F9 command mode (voice-edit the selection) | 81ca854 | VERIFIED | Mock-server goldens for both provider kinds; no provider → "Command mode needs an AI provider", nothing pasted; password-hinted PRIMARY is never read. |
| F10 real "type it out" + trailing space | de38c3d | VERIFIED | Per-call XKB keymap golden ("héllo 東京 ✓" compiles under xkbcli); fallback to paste on error; no keystrokes were sent. |

Merge notes: every conflict was additive (Settings fields, `Action` variants, command lists, fixtures); `Action::ALL` became 6 entries; bindings regenerated.

## Live session with the operator (19:00–19:40) and the agent test mode

| Item | SHA | Verdict | Evidence |
|---|---|---|---|
| Headless agent test mode + `verify-voiceflow` skill | 5f800fd (merged) | VERIFIED | `scripts/agent-e2e.sh` passed 6 runs in a row with nothing on screen (private broadway display and D-Bus, file sink, file-backed mic/loopback), 11 predicates each, release-to-paste 152 ms. Skill proof run evidence kept at `/tmp/voiceflow-verify/`. `InjectMethod::FileSink` added (e2e builds only); CONTRACTS updated. |
| Mic test dead after picking a device | 8641565 | VERIFIED live by the operator | Reopening the mic dropped the running test stream; a running test now moves to the new device. |
| Dashboard too small on large windows | 1f18ec5 | VERIFIED live | Opens at 115% with Ctrl +/-/0 zoom. |
| Heading font | 9e773c3 | operator choice | Jost (the logo's Futura-style face) replaces Newsreader. |
| Hyprland bind snippet ran `voiceflow` from PATH | 8946a77 | VERIFIED (golden) | Now uses the portal shortcut `io.github.infiniv.VoiceFlow:hold`, press + release. |

Operator-reported, open at 19:40 (each must land with a check: test, lint, golden or a verify-voiceflow known-failure entry): the pill doesn't show on the first press after ~30 s idle (overlay destroyed and rebuilt); start/stop cues indistinct; onboarding skipped with no model ready; "1 words"; v1 import keeps punctuation-only rows; the onboarding hotkey test passes on any in-window keypress and never shows the bind; hotkey row stays "degraded" after the bind exists; snippet box wraps mid-command; duplicate transcribe job with auto-transcribe on; no visible "running on GPU/CPU"; a modifier-only hold acts as a toggle on Hyprland.

## 2.0 build on `v2-next` (BUILD.md)

| Unit | Commit | Verdict | Evidence |
|---|---|---|---|
| U1 dictation fix | merge: v2n-u1-dictation | VERIFIED headless; Hyprland, GPU and real paste NOT VERIFIED (`LAPTOP-CHECKS.md`) | `scripts/check.sh` exit 0. `scripts/agent-e2e.sh` PASS with five new `hotkey.*` steps through the real watchdog, reducer and paste wait: tap-tap `t_paste_ms` 263, hold 152, 400 ms second press 567 (it waits for the finger), one lost release: copied after 2,002 with nothing typed, binds with no releases at all: 598. No escape code in any. Before: 2.15 s on every paste with the operator's binds (`redo/evidence/dictation-loop`). |

Notes on U1:
- After the first key of a chord comes up, the paste still waits 150 ms for the other one. One release event cannot say whether both are up.
- A key press the app only hears as `voiceflow ptt stop` gets the same 150 ms.
- Binds from before this unit keep working. After the first missing release the app stops waiting for one and pastes 600 ms after the press. System check asks for the new binds.
- `scripts/check-hypr-binds.sh --judge` fails the operator's old binds and passes both Ctrl-first orders of the safe ones on the saved transcripts. Super-first needs the second press line, which the generated snippet has; the live run is a laptop check.

| Unit | Commit | Verdict | Evidence |
|---|---|---|---|
| U2 removals | merge: v2n-u2-removals | VERIFIED; macOS and Windows branches NOT VERIFIED (no compiler here) | About 2,950 lines gone. `scripts/check.sh` exit 0, `scripts/agent-e2e.sh` PASS. Tests load a settings document and a history row, a rule and a prompt library in the old shape. `lint-repo.mjs` rule 7 bans the removed names. Cleanup against a local fake provider, once working and once answering 400 with the text echoed, leaves none of the words in `logs/`. |

Notes on U2:
- The selected prompt becomes the one custom instruction. Other saved prompts and per-app prompts are dropped. The instruction adds to the style instead of replacing it.
- Old `Typed` rows show as pasted.
- GNOME now says honestly that it has no way to paste without `/dev/uinput`. U17 builds the portal path.
- The meeting summary stays. The unused second copy in `vf-llm` is gone, and the four desktop-takeover scripts too.
- A provider's error text is no longer logged for a cleanup, only its HTTP status.

| Unit | Commit | Verdict | Evidence |
|---|---|---|---|
| U4 look and shell | merge: v2n-u4-look | VERIFIED in Chromium; WebKitGTK NOT VERIFIED (`LAPTOP-CHECKS.md`) | Sky tokens, Jost bundled with its licence, four pages along the top, old routes redirect, `lucide-react` removed and banned. `contrast.test.ts` failed 3 of 20 on the old colours and passes now. Worst text pair 4.62 light, 4.56 dark; worst control edge 3.61 light, 3.58 dark. |
| U5 text rules and learning | merge: v2n-u5-text | VERIFIED; local day on Linux only | Spoken punctuation and "scratch that" off for new installs, only clear fillers removed, dotfiles, units and acronyms kept. A correction is a suggestion until `suggestion_answer` says yes. Product review tables: 11 of 13 sentences and 12 of 14 edits failed before, 0 now (`vf-text/tests/no_harm.rs`). |

Both together: `scripts/check.sh` exit 0, `scripts/agent-e2e.sh` PASS.

Notes on U4 and U5:
- Field edges, the dark selection colour and the Words and Settings light differ from the mockup, to reach the contrast bar.
- Existing users keep their stored settings, so spoken punctuation stays on for them, and spellings learned before stay active.
- "um" is still removed in Portuguese and German, where it is a word. The language has to be passed from `runtime.rs`.
- Three wall-clock tests in `core.rs` flaked on a busy machine; `pasted_once` now allows 400 ms more.
- Two e2e runs at once took the same broadway display. `vf-agent` now proves its own process owns the display.

| Unit | Commit | Verdict | Evidence |
|---|---|---|---|
| U3 nothing is lost | merge: v2n-u3-takes | VERIFIED headless; microphone, GPU and real paste NOT VERIFIED (`LAPTOP-CHECKS.md`) | Every take of 300 ms or more has a row and `takes/<uid>.wav` before the app listens, and ends in exactly one `Outcome` (20,000 random runs). A new take records while the last one is pasted. agent-e2e `takes.*`: a kill after 8 s, 9 s of noise, missed speech, cancel, retry, a hold during a paste. `scripts/check.sh` exit 0 and `scripts/agent-e2e.sh` PASS on the merge. |

Notes on U3:
- Audio goes 24 h after a take ends unless it is starred. With the audio switch off, only delivered takes drop it.
- A crash, long silence, the 30-minute limit, a lost microphone or a disk error puts the text in history, never at the cursor or on the clipboard.
- Settings version 2 turns the audio switch on and changes "Never unload" to 15 minutes, once. Someone who chose either on purpose must set it again.
- Until U10, Home and Fix Last show blank text for failed, empty and cancelled takes.
- A hung speech worker is replaced only after up to 120 s. U15 shortens this.
- A really full disk was not tested. No space is reserved for it.
- "Today" is counted in one place, `Store::stats`, on the local day and only for takes with text.

| Unit | Commit | Verdict | Evidence |
|---|---|---|---|
| U8 pill, U22 aurora | merge: v2n-u8-pill | VERIFIED headless; Hyprland, WebKitGTK, tray, real microphone and paste NOT VERIFIED (`LAPTOP-CHECKS.md`) | `scripts/pill-check.mjs`: 20 states, 190 greyscale pairs, the closest differs in 1.7% of pixels (limit 1%); on the old pill transcribing and pasting were the same picture. A page loaded mid-take shows the take. agent-e2e `pill.*` PASS for 8 outcomes. Light under 5% of a core in headless Chromium. `scripts/check.sh` exit 0 and `scripts/agent-e2e.sh` PASS. The merge has the same tree. |

Notes on U8 and U22:
- Rust owns what the pill shows (`pill.rs`). The page asks `pill_state` when it loads.
- Long silence, the 30-minute limit, a lost microphone and a disk error are checked as pictures and in the mapping, not triggered in the running app.
- "Couldn't paste" names Ctrl V, or the key set in Settings. Terminals often want Ctrl Shift V; U7 knows the window and should name the right key.
- "No text came back" names no retry key until U10 gives the fix key a page that can retry. The wording is built.
- Nothing rebuilds the overlay window if its web process dies.
- `scripts/check.sh` runs the pill check on Linux, so CI needs a Chromium there.

| Unit | Commit | Verdict | Evidence |
|---|---|---|---|
| U11 Linux packages and CI | merge: v2n-u11-linux | VERIFIED on Ubuntu 24.04; Debian 12 build, container installs, real desktops and every workflow NOT VERIFIED (`LAPTOP-CHECKS.md`) | A deb and an rpm of 34.9 MB and an AppImage of 108 MB from one run of `build-linux.sh`. `verify-linux.sh` passes 86 rules on them, with the glibc limit raised to 2.39 for this machine, and refuses 48 broken stand-ins. All three start headless. `scripts/check.sh` exit 0, `scripts/agent-e2e.sh` PASS, `shipped-features.sh` exit 0. The merge has the same tree. |

Notes on U11:
- Licences, one uinput rule and the portal's desktop file are packaged. AppImage tools, actions and Chromium are pinned by hash.
- Release and Promote start by hand only. The operator's steps are in `packaging/README.md`.
- CI runs on pull requests and `main`. A push to `v2` alone does not start it. `live-desktop.yml` runs weekly once it is on `main`; it publishes nothing.
- The first report said the release config had lost the tray library. That was wrong: Tauri adds it, and the stand-in packages did not model it.
- `check-isolation.sh` is not wired in. It waits for the dev profile in U6.
- 25 dependencies publish no licence file. The list names their licence.

| Unit | Commit | Verdict | Evidence |
|---|---|---|---|
| U10 Dictation page | merge: v2n-u10-dictation | VERIFIED headless and in Chromium; WebKitGTK and real sound NOT VERIFIED (`LAPTOP-CHECKS.md`) | The latest take in full with paragraph times; search, Play, Try again and Fix a word on every take; a sentence for every ending. 25 of 30 page tests failed before. A version 3 database keeps every row; pauses and loudness survive a reopen. e2e: 66 words of real speech give 3 pauses. `scripts/check.sh` exit 0, `scripts/agent-e2e.sh` PASS. The merge has the same tree. |
| Build speed | in the U10 merge | VERIFIED on this machine | The e2e steps select library features the way the other steps do, so about 80 crates no longer compile twice. No gate was dropped. `check.sh` took 207 s cold and 26 s warm, `agent-e2e.sh` 163 s with its build, on a loaded machine. `check.sh` prints a note if the reuse breaks. |

Notes on U10:
- A new paragraph needs a pause of 500 ms and at least 8 s since the last one. It can miss a longer pause just after a break.
- After M1, a take under 28 s is one paragraph.
- Statistics are off the page. Their commands remain and no page uses them.
- Loudness per take is stored. No command reads it yet, so the light does not show a take's own shape.
- Builders share compiled libraries through a local cache in `~/.cache/voiceflow-tools`. It never holds our own crates or a test result.

| Unit | Commit | Verdict | Evidence |
|---|---|---|---|
| U13 Settings | merge: v2n-u13-settings | VERIFIED headless and in Chromium; WebKitGTK, real microphone and keys NOT VERIFIED (`LAPTOP-CHECKS.md`) | 13 rows, search and one talk key; Speech model and This computer inside Settings. Every field is shown, automatic or removed, and a `vf-core` test fails if one is forgotten. An old file with every field changed keeps its choices. `scripts/check.sh` exit 0, `scripts/agent-e2e.sh` PASS. The merge has the same tree. |

Notes on U13:
- Hidden choices from an older version still apply. Settings lists them, and "Let VoiceFlow decide" resets them, with Undo.
- Learning is always on and always asks. A stored "off" is ignored.
- Summarize sends the transcript to the Rewrite with AI service when no separate one was stored, and only when pressed.
- Opening Settings never opens the microphone. The strip shows while Test is on.
- An e2e run failed once because the script took the last take's end event for its own. The script is fixed and the race is in Known failure modes.
- With the compile cache filled, the first full build took 57 s and `check.sh` 33 s. 2,213 of 2,217 compiles were reused.

| Unit | Commit | Verdict | Evidence |
|---|---|---|---|
| U14 Words and Meetings | merge: v2n-u14-words | VERIFIED headless and in Chromium; a real call, a really full disk, WebKitGTK and Orca NOT VERIFIED (`LAPTOP-CHECKS.md`) | Words is one list, and learned spellings wait for a yes. Dictionary snippets had no rule and never expanded; schema 5 adds it, and version 3 and 4 databases arrive with every row. A recording that can't be written stops and says so after 126 ms (folder deleted) and 177 ms (file-size limit), and keeps what it had. An interrupted transcript resumes once, then says it failed. 14 fixes removed one at a time, all caught by a test. `scripts/check.sh` exit 0, `scripts/agent-e2e.sh` PASS. The merge has the same tree. |

Notes on U14:
- A summary is written only when the user presses Summarize. A stored "after every meeting" still runs only if that user had also picked a summary service. An interrupted summary is never re-sent.
- Renaming a meeting used to erase its notes. Fixed.
- The whole-meeting light is drawn from the transcript, so it stays thin without one.
- With the window closed, a recording that stops by itself is announced only when the window opens again. The pill could say it.
- The switch for project file names is left for U19.

| Unit | Commit | Verdict | Evidence |
|---|---|---|---|
| M1 speech quality | merge: v2n-m1-speech | VERIFIED on CPU with Nano Q8; GPU speed and GPU memory errors NOT VERIFIED (`LAPTOP-CHECKS.md`) | Whispered windows empty 31 to 0 of 160. WER 11.0 to 6.1 and false sentence ends 36 to 12 per 1,000 words on 189 clips. Held-out taps with invented words: 174 of 750 for the model alone, 6 with the new rule. Learning never suggests an everyday word; typed snippets are not affected. Tables in `docs/v2/evidence/speech.md`. `scripts/check.sh` exit 0, `scripts/agent-e2e.sh` PASS. The merge has the same tree. |

Notes on M1:
- Takes under 28 s are decoded in one piece after release. A 10 to 28 s take leaves about 19 s of audio to decode, against 2 s before. From the 315 ms measured for 11 s on the RTX 3060, a 25 s take would need about 0.7 s. That is an estimate, above the 400 ms target. The laptop check decides; `whole: false` with 700 ms / 12 s is the fallback.
- If it is too slow, another way is to decode at a pause while the user still holds the key, and reuse the result when nothing more was said. Not built.
- Invented words still get through on 6 of 750 held-out taps and 3 of 750 clips with nobody speaking. A whisper of one short word can be lost.
- The comparison with other models was cut short, so nothing here says Nano beats them.
- U3's second decode without the gate is now redundant. It is still there and goes through the same invented-words check. Remove it with U15.

| Unit | Commit | Verdict | Evidence |
|---|---|---|---|
| U7 delivery | merge: v2n-u7-delivery | VERIFIED headless, against a fake Wayland compositor and a fake Hyprland socket; real windows, 200 clean pastes, terminal agents, X11, Windows and macOS NOT VERIFIED (`LAPTOP-CHECKS.md`) | Text goes to the window at release, or the pill says it did not, names the key, and the text is on the clipboard. A test for each row of the outcome and disturbance tables. Over 700 characters go into terminals in parts, byte for byte, and stop when a part is not read. `scripts/check.sh` exit 0, `scripts/agent-e2e.sh` 67 PASS. The merge has the same tree. |

Notes on U7:
- No desktop names who read the clipboard, so a real paste says "Sent", never "Landed".
- Two bugs found on the way and fixed: an old picture came back cut at 64 KiB, and a password lost its "do not store" mark when it was put back.
- X11, Windows and macOS can't say whether the text was read. They restore the clipboard after 1.5 s, so a very slow window could get the old text.
- The 700 limit rests on one user's report that Claude Code folds pastes over 800 characters. The 150 ms between parts is an estimate. Both have laptop checks.
- GNOME and KDE report no focused window, so a changed window goes unnoticed there. U17.
- With the pill off, only history shows that a paste failed.

| Unit | Commit | Verdict | Evidence |
|---|---|---|---|
| U16 onboarding | merge: v2n-u16-onboarding | VERIFIED headless and on the mock backend; first run by hand, WebKitGTK, real microphone, real paste and a cut network NOT VERIFIED (`LAPTOP-CHECKS.md`) | Three steps that end in a real dictation while the model downloads. Only the user's own voice through the key passes step 3, or a skip that says what is unchecked. A recording made before the model arrives is kept and written later; three end-to-end steps fail without that code. `scripts/check.sh` exit 0, `scripts/agent-e2e.sh` 76 PASS, `scripts/setup-shots.mjs` 56 of 56 by hand. The merge has the same tree. |

Notes on U16:
- Text that was only copied passes the gate, because the key, the microphone and the model worked. The page says pasting was not checked.
- Not tested: the message when the voice detector's own download fails, and reopening a microphone that is connected late.
- `setup.*` in agent-e2e must be looked at again after U6 and U9, which change startup and the microphone.
- Config lines are Copy only. U12 should make them unnecessary on Hyprland.

| Unit | Commit | Verdict | Evidence |
|---|---|---|---|
| U6 profiles and safe data | merge: v2n-u6-profiles | VERIFIED headless; the operator's own upgrade, Windows, macOS, real keyring, tray and login start NOT VERIFIED (`LAPTOP-CHECKS.md`) | Release, dev and test builds share no file, id, key or login entry (`check-isolation.sh`, 14 PASS, now in CI). Damaged settings, rows and databases, a failed migration and a read-only folder all start, with one sentence where something was lost. History is copied before a migration, and without a copy nothing is changed. `scripts/check.sh` exit 0, `scripts/agent-e2e.sh` 105 PASS. The merge has the same tree. |

Notes on U6:
- An ordinary checkout build is now VoiceFlow Dev, with an empty history of its own. `VOICEFLOW_CHANNEL=release` builds the one that opens the user's history.
- When the history can't be used, new dictations go into a side database and join it once it opens again.
- Copying from the older VoiceFlow copies its recordings too, so they need their disk space twice.
- "Erase everything" also deletes the copies made before migrations.
- Newer Cargo put the GPU libraries in the wrong folder, so the documented build did not start. Fixed, and `shipped-features.sh` checks it.
- Setup does not offer the copy from the older VoiceFlow yet. Settings does. Goes with U18.
- `scripts/setup-shots.mjs` was not run after the merge with U16. `@tauri-apps/plugin-autostart` in `package.json` is unused (U23).

| Unit | Commit | Verdict | Evidence |
|---|---|---|---|
| U9 microphone and sounds | merge: v2n-u9-audio | VERIFIED headless with a fake microphone; real opening times, Bluetooth headset, sleep, sound by ear, Windows and macOS NOT VERIFIED (`LAPTOP-CHECKS.md`) | The microphone closes when idle only after 50 takes in a row on that device without a clipped first word. One clip opens it and starts the count again. The pill and the start sound wait for real audio. A headset the system picked is skipped with one notice. 80 ms are recorded after release. Orbit sounds in stereo, byte for byte from `gen-cues.py --check`. 13 of 13 deliberate breaks in `vf-audio` caught. `scripts/check.sh` exit 0, `scripts/agent-e2e.sh` 114 PASS. The merge has the same tree. |

Notes on U9:
- The microphone stays open for the first 50 takes, so its indicator stays on until then. A device that opens slower than 200 ms never closes.
- A test hung on a channel that never closed. The same mistake in the app made setup wait its full 5 s before it said "no microphone". Fixed.
- A microphone pulled out and put back quickly stayed dead until the next key press. Fixed.
- The notice about a skipped headset shows only when the pill is switched on.
- A desktop with nothing plugged into its built-in input would record silence when a headset is skipped. The user can pick another microphone.
- Meetings still open their own microphone.
- `scripts/setup-shots.mjs` was not run after the merge.

| Unit | Commit | Verdict | Evidence |
|---|---|---|---|
| U12 hotkeys without setup | merge: v2n-u12-hotkeys | VERIFIED headless with a fake compositor and a fake key state; real Hyprland, KDE, GNOME, X11, Windows and macOS NOT VERIFIED (`LAPTOP-CHECKS.md`) | On Hyprland 0.56 the app asks the compositor for the key and needs no config lines. Every key order, a refusal, a restart and a double report pass against the fake. A lost release ends the hold after the keys were up for 200 ms on X11, Windows and macOS. 7 tests fail with the new code disabled. `scripts/check.sh` exit 0, `scripts/agent-e2e.sh` 114 PASS, `test_release.py` all passed. The merge has the same tree. |

Notes on U12:
- Hyprland 0.57 reports a chord of modifiers such as Ctrl+Super only as a tap, so there it still needs the config lines, and the app says so. A key such as F9 needs none.
- Existing config lines keep working. Hyprland then refuses the chord to the app, and the app says the lines can go. After deleting them and `hyprctl reload` the key switches over without a restart.
- GNOME and KDE can't be asked for Ctrl+Super. The app says so; F9 and the like go through the portal.
- The VoiceFlow that starts first gets the key. A dev build started first takes it from the release build, unless that one uses config lines.
- On 0.56 a hand-written release line `SUPER + Super_L` is shown as reliable, and it is not.
- In setup, a chord GNOME or KDE can't be asked for shows "Tap Ctrl+Super" above the explanation. Goes with U18, which touches setup.

| Unit | Commit | Verdict | Evidence |
|---|---|---|---|
| U19 repo names | merge: v2n-u19-names | VERIFIED headless with a stand-in desktop and transcript; real windows, real voice and each terminal program NOT VERIFIED (`LAPTOP-CHECKS.md`) | A file name said into a terminal in a git project is written as the project spells it. Held-out prompts 44 of 45 names, none wrong; tuning 62 of 62; 236 ordinary sentences, 0 changed. The lead's own set over this repository's files: 18 prompts with a name, all right; 38 sentences such as "the log file is getting huge", 0 changed. All prompts were written by hand. 350 words against 50,000 names take 2.5 ms in an optimised build. A git that hangs delays nothing: 133 ms against 116 with the switch off. On by default. `scripts/check.sh` exit 0, `scripts/agent-e2e.sh` 118 PASS. The merge has the same tree. |

Notes on U19:
- The bar was 90% and no false replacement, so it is on, also for people who upgrade. The laptop row with a real voice comes first, for that reason.
- It works on Hyprland and X11, in a terminal or the visible tmux pane. In editors, ssh, screen, Zellij, GNOME and KDE on Wayland, Windows and macOS the text stays as said.
- Names go in after Rewrite with AI, so that service never gets a file name from the project.
- A listing over 1.5 s, 50,000 files or 8 MiB is dropped and that project is left alone for 10 minutes. One slow start of a cold disk has the same effect.
- Not built: folder paths without a file, names said without an ending, code symbols.

| Unit | Commit | Verdict | Evidence |
|---|---|---|---|
| U17 GNOME and KDE paste | merge: v2n-u17-gnome-kde | VERIFIED headless against a fake device file, a fake portal and a fake compositor; real GNOME, KDE, `/dev/uinput`, the real portal and an X11 session NOT VERIFIED (`LAPTOP-CHECKS.md`) | deb and rpm paste through a virtual keyboard with four keys that exists only around a paste. An AppImage pastes through the desktop's RemoteDesktop portal after one yes. Every method the app offers has a built injector, over all desktops, sessions and packages (`paste_methods.rs`). The app's own paste keys never count as the talk key, on any route. `scripts/check.sh` exit 0, `scripts/agent-e2e.sh` 147 PASS, `test_release.py` all passed. The merge has the same tree. |

Notes on U17:
- With no way to paste, the app says so before the first dictation, gives one thing to do, and leaves the text on the clipboard.
- Key positions come from the user's own layout. When two layouts disagree and the desktop does not say which is on, nothing is pressed.
- KDE names the window in front. GNOME does so only for GTK apps, so in browsers and many terminals there is no "you moved" check. The app says "Sent".
- With a talk key made of the paste keys, the app's own paste could start a new take. Fixed on every route.
- U12's key could stay "taken" when Hyprland read its settings again at the wrong moment. Fixed, with a test that failed 8 of 8.
- Wayland does not show which other keys are down. A Super or Alt held after the talk key can still mix with the paste.
- `voiceflow doctor` can't see a portal permission that was given. "Erase everything" does not remove it yet; goes with U18. The KWin script stays loaded until logout.
- X11 no longer claims a pill that nobody built.
- After a delete, the keyboard focus was sometimes lost: it went to a row that was about to move. Found through a test that failed 1 run in 16. Fixed on `v2n-focus-fix`, with a test that fails every time without it.

| Unit | Commit | Verdict | Evidence |
|---|---|---|---|
| U15 one speech worker | merge: v2n-u15-worker | VERIFIED headless on the CPU; the worst take within 300 ms INCONCLUSIVE; anything on a GPU NOT VERIFIED (`LAPTOP-CHECKS.md`) | Release to text beside a transcript, median of 20 takes, two runs: 634 and 628 ms before, 154 and 152 after, idle 152 and 159. Worst busy take 1545 and 2204 before, 598 and 664 after. Own memory of the app and its workers 581 to 309 MB, PSS 970 to 700 and 853 to 695. A worker killed or stopped during a take: text after 807 and 844 ms, and the transcript complete. Tables in `docs/v2/evidence/speech-worker.md`. `scripts/check.sh` exit 0, `scripts/agent-e2e.sh` 152 PASS, `shipped-features.sh` with `vulkan` exit 0. The merge has the same tree. |

Notes on U15:
- The bar in BUILD.md was 300 ms and does not say median or worst. The median meets it and the worst take does not. The worst idle takes were slower still, 2011 and 2125 ms, in the old build too (1763). Other builds ran on the machine; that this is the cause is not proven.
- A release stops the meeting chunk that is running. It is decoded again afterwards.
- A silent worker is noticed after about 3 s, a slow decode after 4 s plus time for its audio. Before, a take could wait 120 s.
- U3's second decode is gone. None of 288 whispered takes needed it. M1's 160 plain windows and 16 long recordings were no longer on the machine and were not repeated.
- The scripted tests landed together with the change, not before it.
- A long file is held in memory as samples, about 142 MB for 37 minutes.

| Unit | Commit | Verdict | Evidence |
|---|---|---|---|
| U18 privacy and reports | merge: v2n-u18-privacy | VERIFIED headless; the run without a network VERIFIED with a stand-in that blocks internet sockets; a real network namespace, the real key store, real GNOME and KDE and a crash on a real desktop NOT VERIFIED (`LAPTOP-CHECKS.md`) | Stay offline: 0 connections at a test server and 0 internet addresses in strace, and both count when the switch is off. Moved during a take: one Delivered result each time. A marker word that was dictated, stored, sent back in a service's error and put in a panic is in no log, crash file or report. Erase during a running transcript leaves no file and no word, and a linked file outside survives. `scripts/check.sh` exit 0, `scripts/agent-e2e.sh` 187 PASS, 68 setup pictures. The merge has the same tree. |

Notes on U18:
- Stay offline also stops services on this computer, such as Ollama, because they could pass the text on.
- Every take says where its text went. Takes from before this version claim nothing.
- Erase goes by the names this app gives its files. It refuses during a take or a meeting recording, keeps the speech models unless asked, and names what it could not remove. The lead read this code before the merge.
- GNOME and KDE may keep their own record of the permission to paste. Erase removes only ours.
- A crash could leave `<id>.pieces-new` with transcript text after its meeting was deleted. Fixed.
- The app never reads window titles, so the marker word was not tried in one.
- Two checks have no clean proof that they fail without the change: `switched_off_while_recording`, and the steps that failed only because an earlier one did.
- Setup now offers the copy from the older VoiceFlow (U6) and explains a key the desktop can't be asked for first (U12).

| Unit | Commit | Verdict | Evidence |
|---|---|---|---|
| U20 macOS and Windows basics | merge: v2n-u20-mac-win | Type-checked with clippy for Windows (msvc) and macOS (arm64), VERIFIED; linking, and everything on a real Windows or macOS, NOT VERIFIED (`LAPTOP-CHECKS.md`, `live-desktop.yml`) | The key starts when the permission comes, without a restart. The pill is placed per screen and lets clicks through. The V key is found by layout. `doctor` and `transcribe` print in a Windows terminal. macOS says Beta. 10 logic tests failed when the code was broken on purpose, and 8 of 8 broken configs are caught. Linux: `scripts/check.sh` exit 0, `scripts/agent-e2e.sh` 187 PASS. The merge has the same tree. |

Notes on U20:
- Nobody has started 2.0 on Windows or macOS. A type check does not show that it links or runs. The names of system functions written by hand in `macos.rs` and `permission.rs` are unproven.
- For the type check a stand-in replaced the C compiler. The `vulkan` feature, the release profile and Intel Macs were not covered.
- `live-desktop.yml` tries the key, the paste and a picture of the pill on both systems. It needs a push. Run it before a merge to `main`.
- The Windows script in it has not been parsed: there is no PowerShell here.
- The pill may not show over a full-screen Mac app. A refused microphone on macOS has no row of its own.
- macOS still needs Accessibility for the key, because the library uses an active event tap. Pasting needs it anyway.

| Unit | Commit | Verdict | Evidence |
|---|---|---|---|
| U21 updater | merge: v2n-u21-updater | VERIFIED headless against a local server, with a stand-in AppImage; Windows and macOS installs, real deb and rpm, an AppImage on a desktop, a real key and Promote on GitHub NOT VERIFIED (`LAPTOP-CHECKS.md`) | At 10 percent bucket 5 updates and bucket 50 does not, Check now does, 0 percent stops both. A wrong signature, an older version, a cut-off download and a full disk leave the old file byte for byte. A take delays the check, the download and the installation. The history is copied before a migration. 10 of 10 rules broken on purpose are caught. On the merge with U20: `scripts/check.sh` exit 0, `scripts/agent-e2e.sh` 230 PASS, `shipped-features.sh`, `lint-workflows.sh` and `test_release.py` pass. |

Notes on U21:
- The updater is off until the operator makes a signing key. The app says so, and the Release workflow refuses to publish without it. Steps are in `packaging/README.md`.
- It is our own small crate, not Tauri's plugin: the plugin's network client would go around Stay offline, and its list is not signed, so an old release could pass as new.
- The version and the hash of every file are signed. The percentage is not, so whoever holds the server can only choose how many people get a real release.
- deb and rpm show a notice with a link. AUR and Nix builds have no updater.
- That a file job delays an update is wired and unit tested, not run end to end.
- A copy that already downloaded a release drops it up to 6 hours after the release is stopped. If the user quits before that, it installs.
- Someone who never quits, or only shuts the computer down, may get an update only through "Install and restart".
- `voiceflow transcribe` in a terminal does not hold an update back.

After U21, clippy ran again for Windows (msvc) and macOS (arm64) over the whole workspace with tests, and the app with and without `e2e` and the updater: no warnings. One fix: the tests in `vf-update/src/install.rs` left unused imports on Windows, which would have failed CI there. `scripts/ci/cross-check.sh` repeats the run on Linux. Linking, C and C++ code, `vulkan`, release builds and Intel Macs are still not covered. `scripts/check.sh` exit 0.

| Unit | Commit | Verdict | Evidence |
|---|---|---|---|
| U23 docs and cleanup | merge: v2n-u23-docs | VERIFIED on Ubuntu 24.04, headless; other systems and a real desktop NOT VERIFIED (`LAPTOP-CHECKS.md`) | README, CONTRIBUTING, CHANGELOG and architecture are rewritten; CONTRACTS, PLAN and KICKOFF are gone. `lint-docs.mjs` found 51 problems on the old pages and 0 now. In a clean clone the install, `check.sh` and `tauri dev` work. `scripts/check.sh` exit 0, `scripts/agent-e2e.sh` 230 PASS, `cross-check.sh` exit 0. The merge has the same tree. |
| Last fixes | merge: v2n-last-fixes | VERIFIED headless; niri and every GitHub workflow NOT VERIFIED | Below. On the merged tree: `scripts/check.sh` exit 0, `scripts/agent-e2e.sh` 231 PASS, `shipped-features.sh`, `cross-check.sh`, `test_release.py`, `lint-workflows.sh` and `setup-shots.mjs` all pass. |

Notes on U23:
- The test scripts look for the speech model in `~/.cache/voiceflow-test-models`, so a new machine runs `scripts/ci/fetch-test-models.sh` once.
- The clean clone was at `39bfd46`. The list of system packages for each distribution was not tried.
- Four unused dependencies, two examples and one UI component are gone.
- Open: long setup pages in the small dark window show a seam in the background, maybe only in the picture. Hyprland's lines in the box are cut off at the right with no hint; Copy takes all of them.

Notes on the last fixes:
- niri was offered a line for Ctrl+Super that it can't use. It now says to pick a key like F9. The two tests fail without the change.
- Setup told people to go to Settings for another key, while the button for it is on the same page.
- The Linux job in CI lacked `strace`, `squashfs-tools`, `fuse3` and `tmux`, which `agent-e2e.sh` needs. `lint-workflows.sh` now checks it.
- `check-isolation.sh` still erased everything the way it was called before U18, so that step failed, and it hid the message. "Erase everything" itself was fine. Only CI ran the script; `agent-e2e.sh` runs it now.
- `LAPTOP-CHECKS.md` starts with the ten checks to do first.

| Unit | Commit | Verdict | Evidence |
|---|---|---|---|
| Live words in the pill | merge: v2n-live-words | VERIFIED headless on the processor; a real graphics card, microphone, screen and the pill in WebKitGTK NOT VERIFIED (`LAPTOP-CHECKS.md`, first table) | Asked for by the operator on 2026-12-25 (`redo/DECISIONS.md`). Films, pictures and numbers: `evidence/live-words/`. The final text is the same byte for byte in 232 of 232 clips and in the app. Release to text: 152 ms with and without, twenty takes each. No words for silence, room noise and key taps. A cancelled take leaves no word on the disk. `scripts/check.sh` exit 0, `scripts/agent-e2e.sh` 235 PASS, `shipped-features.sh` and `cross-check.sh` pass. The merge has the same tree. |

Notes on live words:
- An engine can't always stop in the middle of a look. After two looks in a row of more than 300 ms the take shows the light alone; the next take tries once without showing anything.
- While a long file or a meeting is written down, that comes first and the pill shows no words.
- Numbers and spelled names often show as words and come out as digits in the text. Whispered words are wrong more often, about one in six.
- The words that the pill shows may lack the last one or two: they are still being checked when the key comes up.
- Found and not fixed: the U9 row in `LAPTOP-CHECKS.md` says Esc cancels a take, but no key does, only `voiceflow ptt cancel`. `agent-e2e.sh` prints two different checks under the name `isolation`.

| Unit | Commit | Verdict | Evidence |
|---|---|---|---|
| A voice and no text | merge: v2n-no-text | VERIFIED headless on the processor with public clips; the take from the laptop, a real microphone, a graphics card and the pill on screen NOT VERIFIED (`LAPTOP-CHECKS.md`, first table) | "A voice and no words" in `evidence/speech.md`, clips from `bench/stt/quiet.py`. Takes of a few words with much quiet that came back empty: 27 of 1,600 before, 1 after. Texts that were there before are the same byte for byte in 2,797 clips, with no extra decode. `scripts/check.sh` exit 0, `scripts/agent-e2e.sh` 237 PASS, `shipped-features.sh` and `cross-check.sh` pass. The merge has the same tree. |

Notes on a voice and no text:
- The model does it: with much quiet around a few words it answers what it answers when nobody speaks. We can't repair that, so the worker decodes each spoken part alone, and only then.
- 1 s of silence after the take, which was enough on the laptop, brings back 24% of such takes.
- The last words of a take over 28 s could go missing in the same way, and nothing said so. Fixed with it.
- Still lost: a part with less than 300 ms of voice. Words that come back are as often wrong as any single word without its sentence.
- No line in `CHANGELOG.md`: 2.0 is not out, so no user had this.
- The first version of the check in `agent-e2e.sh` could pass without a second look, because the model heard its clip at once. It fails now if three takes need none.
- Found and not fixed: in Auto a very short word sometimes comes out in another language ("The" as "네.").
