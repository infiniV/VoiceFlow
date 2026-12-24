# VoiceFlow 2.0 build spec

Goal: a dictation app that people who dictate long prompts to coding agents choose over the alternatives. Every word
lands, in the right window, and none of it leaves the machine.

`docs/v2/redo/DECISIONS.md` overrides this file. Reasons and measurements are in `docs/v2/redo/answers/`. Results go in
`docs/v2/LOG.md` as VERIFIED, NOT VERIFIED or INCONCLUSIVE. Checks that need the laptop are listed with commands in
`docs/v2/LAPTOP-CHECKS.md`.

## How units run

- One builder per unit, on branch `v2n-<unit>` in `~/work/voiceflow-wt/<unit>`, with `CARGO_BUILD_JOBS=3`. Three at most.
- Each unit first lands a check that fails, then the change that makes it pass.
- `scripts/check.sh` passes on the merge result before `v2-next` moves. Units that touch dictation, delivery, speech or
  storage also pass `scripts/agent-e2e.sh`.
- **devbox** checks run headless on the build server. **laptop** checks need Hyprland, a GPU, a microphone, sound, the tray,
  the pill on a real screen, or a real paste. They stay NOT VERIFIED until someone runs them there.
- The build server's disk is shared. At most two target folders exist at once, the main checkout's included, so a third builder does
  work that needs no compiler until a slot is free. Three since 2026-12-24 23:20, while the other project is idle and 20 GB stay free. `df -h ~` before every build; below 15 GB free, clean our own folders first.
  `cargo clean` in a worktree as soon as its branch is merged, and in the main checkout when its target passes 15 GB.
- A file has one owner per wave. `app/src/lib/bindings.ts` is generated, so whoever merges second regenerates it.

## Order

| Wave | Units | Runs |
|---|---|---|
| 1 | U1 dictation fix | alone |
| 2 | U2 removals | alone: it touches every layer |
| 3 | U3 nothing is lost · U4 look and shell · U5 text rules and learning | 3 in parallel |
| 4 | U8 pill, with U22 aurora · M1 speech quality | 2 in parallel, while U3 finishes |
| 5 | U6 profiles and safe data · U7 delivery | 2 in parallel, once U3 is merged |
| 6 | U9 microphone and sounds · U10 Dictation page · U11 Linux packages and CI | 3 in parallel |
| 7 | U12 hotkeys without setup · U13 Settings · U14 Words and Meetings | 3 in parallel |
| 8 | U15 one speech worker · U16 onboarding · U17 GNOME and KDE paste | 3 in parallel |
| 9 | U18 privacy and reports · U19 repo names · U20 macOS and Windows basics | 3 in parallel |
| 10 | U21 updater | alone |
| 11 | U23 docs and cleanup | alone, last |

A unit starts as soon as nothing it touches is in progress; the waves are the default, not a barrier.

## Units

### U1. Dictation fix
- **User gets:** text about 2 s sooner. Tap to start and tap to finish, or hold and let go. No stuck holds.
- **Owns:** `vf-core/dictation.rs`, `vf-input/{watchdog,snippet,lib}.rs`, `vf-output/{pipeline,lib}.rs`, `vf-platform/{report,hypr_binds}.rs`,
  hotkey loop in `core.rs`, `runtime.rs`, `e2e/`, `scripts/agent-e2e.sh`.
- **Builds, as one unit:** (1) Hyprland binds that report the release in every key order, from one generator, and a System check
  row that spots the old binds; (2) a press under 500 ms latches, a longer one is hold-to-talk, a second press ends either;
  (3) the paste waits for the real release of that second press. If the key never comes up, the text goes to the clipboard.
- **Check (devbox):** tap-tap, hold, and a 400 ms second press each paste the text with no modifier down, through the real
  watchdog, reducer and output pipeline, and again through the headless app. Today: 2.15 s, and a tap ends the take.
- **Check (laptop):** the generated snippet in the sandboxed Hyprland, all key orders; then real use.

### U2. Removals
- **User gets:** a smaller app, and no feature that looks finished and is not.
- **Owns:** everything it deletes: command mode, Type mode, media pause, prompt library (one custom instruction stays),
  `stt.incremental`, fuzzy rules, `XxHotkey`, `RemoteDesktop` and portal clipboard in capabilities, `selection.rs`,
  the unused summarizer, desktop-takeover scripts.
- **Also:** dictated text and learned words leave the log; the pill stops repeating partial text.
- **Check (devbox):** a settings file and a history row written by the old build still load (`mode: Type`, `Typed`);
  `lint-repo.mjs` bans the removed names; a canary phrase dictated with cleanup on never appears in `logs/`.

### U3. Nothing is lost
- **User gets:** every take is in history with its audio for a day, even if it failed, was cancelled, or the app crashed.
  Retry on any of them. Talk again while the last one is still pasting.
- **Owns:** `vf-core/dictation.rs` (becomes the take machine in `redo/evidence/architecture/take_machine.rs`), `runtime.rs`, `idle.rs`,
  `history_audio.rs`, a new `take/` module, `vf-store/dictations.rs` and schema V3 for `dictations`.
- **Rules:** the file and row exist before "listening". Every take ends in one outcome. A lost release ends after 60 s of silence and
  a latched take after 5 minutes, and neither pastes. 30 minutes is the limit. With the audio switch off, only delivered takes
  drop their audio. Crash text goes to history with a notice. Silence, a dead microphone and missed speech get different
  outcomes; missed speech is decoded again without the voice gate.
- **Check (devbox):** kill the app 8 s into a take and restart: the text is in history. 9 s of noise leaves a row with audio. A hold
  started while a paste is running is transcribed. An empty decode on speech leaves a row with Retry. 20,000 random runs
  of the machine end every take exactly once.

### U4. Look and shell
- **User gets:** the Sky look, Jost everywhere, four pages along the top, readable text.
- **Owns:** `app/src/styles/`, `DESIGN.md`, `components/ui.tsx`, `App.tsx`, `app/public`.
- **Check (devbox):** a contrast test in `check.sh` fails under 4.5:1 for text and 3:1 for control edges; ESLint bans
  `lucide-react`; screenshots of each page in both themes beside `redo/sky/shots`.

### U5. Text rules and learning that do no harm
- **User gets:** "remove the trailing comma" stays that way. Fixing "red" once never changes "red" elsewhere.
- **Owns:** `vf-text/`, `vf-store/learning.rs`, the learning commands, `Text` defaults.
- **Rules:** only clear fillers go by default. Spoken punctuation and "scratch that" are off by default. A learned spelling is a
  suggestion until the user says yes. Removing a heard form removes its rule. Days are local, not UTC.
- **Check (devbox):** the 13 sentences and 14 edits in `redo/evidence/product/` become table tests: 10 and 11 fail today.

### U6. Profiles and safe data
- **User gets:** a test build can't touch their data, and a bad file never stops the app from starting.
- **Owns:** new `vf-core/profile.rs`, `vf-store/{schema,import,lib}.rs`, settings loading, `core.rs` startup, autostart.
- **Rules:** release, dev and test profiles; dev is the default. Files are deleted only inside our own data folder. The database is
  copied before a migration. Settings load section by section. v1 import happens on a button.
- **Check (devbox):** `scripts/ci/check-isolation.sh`; retention leaves a v1 audio path alone; an unknown setting, an unknown row
  value, a newer database and a failed migration each start the app with the rest intact.

### U7. Delivery that tells the truth
- **User gets:** text in the window they spoke to, or a clear message with the text on the clipboard. Long prompts stay readable
  in terminal agents.
- **Owns:** `vf-output/`, the deliver step in `take/`.
- **Rules:** the target window is recorded at release. If it changed: the old window on Hyprland, otherwise the clipboard and a message.
  Own the clipboard before sending the keys. Ctrl+Shift+V in known terminals, Ctrl+V elsewhere, never PRIMARY. No read within
  1.5 s means "not landed" and the text stays. Images on the clipboard survive. Pastes to terminals over 700 characters go in
  ordered parts and stop if focus moves.
- **Check (devbox):** fake clipboard and window tests for each row of the outcome table in `dictation-loop.md` Q3; 2,000
  characters arrive as parts of 700 or less, byte for byte.
- **Check (laptop):** `land.sh`, 200 clean pastes, 0 lost.

### U8. Pill
- **User gets:** six outcomes they can tell apart without colour, and never a stale pill.
- **Owns:** `app/src/overlay/`, `windows.rs`, overlay events. Draws the light through one component, `overlay/light.ts`, on the aurora from U22.
- **Check (devbox):** every state in greyscale is a different picture; a page loaded mid-recording shows recording; words from
  `design.md` Q5. **Laptop:** the pill on Hyprland, 5 minutes, no stutter.

### U9. Microphone and sounds
- **User gets:** the microphone closes when idle, a headset keeps its music quality, and the Orbit sounds play in stereo.
- **Owns:** `vf-audio/`, `app/src-tauri/cues/`, `scripts/gen-cues.py`.
- **Rules:** a device may close only after 50 takes with no first word clipped. One clip puts it back to always open. A Bluetooth
  microphone the system picked is skipped for the built-in one, with one notice. Losing the device ends the take and keeps it.
- **Check (devbox):** a fake device with a set opening delay clips nothing and reverts after one clip; unplugging mid-take keeps the
  audio; cues are stereo, bass is centred, and note counts and lengths differ. **Laptop:** opening times, a listen.

### U10. Dictation page
- **User gets:** the last take in full, as paragraphs with times. Older ones, search, Try again, Play, Fix a word.
- **Owns:** `routes/Home.tsx` (becomes `Dictation.tsx`), `FixLast.tsx` (deleted), pause times and levels in `vf-store`.
- **Check (devbox):** a failed row offers Try again and Play; a 140-word take renders its paragraphs; the fix key opens the latest
  text in edit; a second try is never pasted by itself.

### U11. Linux packages and CI
- **User gets:** a deb, rpm and AppImage that install and start.
- **Owns:** `.github/`, `scripts/release/`, `scripts/ci/`, `packaging/`, Linux bundle config. Starts from `laptop/q-shipping`.
- **Check (devbox):** `actionlint`, `verify-linux.sh` with rpm rules, `preflight.sh`. The container build and install test run
  here only if a container runtime is available, otherwise **laptop**. CI runs `agent-e2e.sh` and compiles the shipped features.

### U12. Hotkeys without setup
- **User gets:** the key works on Hyprland with nothing to paste, and a lost release heals in 200 ms where the system can tell.
- **Owns:** `vf-input/` (new `wl_hotkey.rs`, key-state checks for X11, Windows, macOS), `facts.rs`.
- **Check (devbox):** a fake key state with the release dropped ends the take within 300 ms; the protocol client against a fake
  compositor. **Laptop:** `run.sh` with no binds.

### U13. Settings
- **User gets:** 13 rows and a search box instead of 48 fields. One talk key. Speech model and "This computer" live here.
- **Owns:** `routes/Settings.tsx`, `settingsFields.ts`, `Models.tsx` and `System.tsx` (deleted as pages).
- **Check (devbox):** 13 rows visible; "clipboard" finds per-app settings; every old field is listed as shown, automatic or removed.

### U14. Words and Meetings
- **User gets:** plain lists, "Is this right?" for learned words, a meeting page with room for the transcript.
- **Owns:** `routes/Dictionary.tsx` (becomes `Words.tsx`), `routes/meetings/`, `vf-meetings/recorder.rs` error path.
- **Check (devbox):** a learned word is inactive until Yes; a full disk stops a recording and says so within 1 s; a job
  interrupted by a crash resumes or says it failed.

### U15. One speech worker
- **User gets:** dictation stays fast during a meeting transcript. About half the memory. Model unloads after 15 idle minutes.
- **Owns:** `vf-stt/{supervisor,protocol,worker}.rs`, `vf-meetings/jobs.rs`. No change to how speech is cut or decoded: that is M1.
  Removes the second decode in `take/` that M1 made redundant.
- **Check (devbox):** release to text during a file job stays within 300 ms of an idle one (1.6 to 2.9 s today); changing CPU/GPU changes
  the worker; the probes on `laptop/q-architecture` return text.

### U16. Onboarding
- **User gets:** three steps that end in a real dictation. The download runs meanwhile.
- **Owns:** `routes/Onboarding.tsx`.
- **Check (devbox):** setup can't finish without a transcript on screen or an explicit skip. **Laptop:** a first run by hand.

### U17. Paste on GNOME and KDE
- **User gets:** text lands on the two biggest Linux desktops.
- **Owns:** `vf-output/src/linux/uinput.rs`, `paste_row`, the udev rule in `packaging/`.
- **Check (devbox):** every method reported OK has a built injector. **Laptop or VM:** a real paste on each.

### U18. Privacy and reports
- **User gets:** an offline switch that is provable, a reset that resets, and one button that saves a report without their words.
- **Owns:** log config, panic hook, HTTP clients, `reset_all`, report command.
- **Check (devbox):** a dictation runs in a network namespace with no interfaces; after reset the data folder and key store are empty;
  a dictated marker phrase is in neither the log nor the report.

### U19. Repo names
- **User gets:** "settings fields dot ts" lands as `settingsFields.ts`.
- **Owns:** new crate `vf-context`, one call in `take/`.
- **Check (devbox):** 100 spoken prompts over a fixture repo: 90% of names right, no false replacement. Misses the bar: off by default.

### U20. macOS and Windows basics
- **User gets:** an app that starts, hears the key, shows the pill in place and pastes. Mac stays a labelled beta.
- **Owns:** `overlay.rs`, `macos.rs`, `windows.rs`, `facts.rs` for both, plists.
- **Check:** compiles in CI after a push. Behaviour is NOT VERIFIED here; `live-desktop.yml` or a real machine settles it.

### U21. Updater
- **User gets:** quiet updates that can be stopped. **Owns:** updater module, `promote.yml`.
- **Check (devbox):** against a local server, bucket 5 updates at 10 percent and bucket 50 does not; never during a take.

### U22. Aurora
- **User gets:** the ribbon. **Owns:** `app/src/lib/aurora.ts` only; the pill and pages already call it.
- Approved 2026-12-24. Built from `redo/sky/aurora.js` by the U8 builder.
- **Check (devbox):** deterministic frames; reduced motion stands still; under 5% of a core headless. **Laptop:** the operator's eye.

### U23. Docs and cleanup
- **User gets:** a README and CONTRIBUTING that describe this app. **Owns:** `README.md`, `CONTRIBUTING.md`, `docs/`, `media/`.
- `CONTRACTS.md` and `PLAN.md` go; a one-page `docs/architecture.md` replaces them.
- **Check (devbox):** a linter finds every command the docs name; the steps work in a clean clone.

### M1. Speech quality
- **User gets:** every whisper comes back as text, and sentences don't break where they paused.
- **Owns:** `vf-stt/` (worker, segmenting, `tc.rs`), `catalog.json`, the everyday-word gate in `vf-text`, `bench/stt`,
  `crates/vf-bench`. Starts from `laptop/q-models`.
- **Rules:** `redo/answers/models.md` §3. Keep Nano Q8, Auto, verbatim. The gate finds pauses and never drops a take. At 28 s without a
  pause, cut at the quietest point. Keep the text of a decode that was cut off. A GPU memory error costs one take on the CPU.
- **Check (devbox, CPU):** the `hush` set is run before the gate changes, and the text it produces is counted. Whispered windows: 0 empty.
  Cut settings are picked from measured WER and false sentence ends (near 10 per 1,000 words). An everyday word is never learned.
  **Laptop:** release to text on the operator's GPU.

## Not doing

- **Merging ten crates into two.** The report recommends it for tidiness. It touches every file, blocks every other unit, and the user
  gets nothing. The rule that no `vf-*` crate may use another is dropped instead, since that rule caused the duplicates.
- Live text in the pill, a separate small fix window, sync between machines, Flatpak, CUDA, a daemon.

## Needs the operator, and money

Apple's $99 a year, the SignPath application, updater and rpm keys, GitHub environments. Nothing here buys or applies for anything.
