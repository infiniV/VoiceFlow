# Operator decisions (2026-12-24)
1. v2.0 is for people who dictate long prompts to coding agents first. General dictation comes with it.
2. Recent dictation audio is kept by default so a failed one can be retried: local only, about a day, one switch to turn
   it off. This replaces the old `keep_audio: false` default.
3. Remove command mode, Type mode, media pause and the prompt library, including their settings, UI, commands and tests.
4. The microphone closes when idle, on condition that the first word is never clipped. If a device cannot open fast
   enough, that condition wins; say how it is measured.
Earlier: redo v2 on `v2-next` with Opus 5.6 at medium effort; keep `v2` and PR #48 as they are.
5. Sound cues (21:53): the current ones sound AI-generated. The operator wants them soft, round and orb-like, heavier and
   bassier. This replaces the pitches and the 3 ms attack in design.md Q6. Candidates: `/data/voiceflow-v2/redo/sounds/`;
   the operator picks the set.
   Picked (21:59): the "deep" set, with a more surround feel. Stereo candidates `deep-wide.wav` and `deep-orbit.wav` from
   `sounds/surround.py`; the operator picks one. v2-next must play cues in stereo: `vf-audio/src/playback.rs` accepts only
   mono today and copies it to every channel, and the cue test caps files at 30 KB.

## Waiting on the operator (22:02); the plan uses these defaults until they answer
- Audio switch off: a failed or empty take still keeps its audio for 24 h.
- After a crash, recovered text goes to history with a notice, not to the clipboard.
- Cancel also keeps the audio for 24 h, so a wrong press can be undone.
- The speech model unloads after 15 idle minutes.

## Checked by the coordinator
- Retention deletes files outside our data dir: true (`vf-store/src/dictations.rs`, `apply_retention` + `import.rs` storing
  v1 paths). Not hit on this machine: retention is Forever, no live row points at `~/.VoiceFlow`, all 46 v1 recordings are
  there. v2-next must only ever delete inside its own data dir, with a test.

## Shipping: waiting on the operator (22:05); the plan uses these defaults, but nothing is bought without a yes
- 2.0 supports Linux and Windows; macOS is a labelled beta until someone uses it daily.
- Apple Developer ($99/year): only before the first public Mac build. Windows signing: SignPath (free).
- deb and rpm install a uinput rule so paste works on GNOME and KDE; the description says what it allows.
- Local, needs a yes: point autostart and the menu entry at `target/vulkan/debug/voiceflow`; delete the merged build folders
  (agent, e2e, e2e-gpu, f1-f10, fixes, pill, quality; about 300 GB). Never delete `vulkan`.

## Checked by the coordinator (shipping)
- True: no Info.plist while the mic opens at startup; RemoteDesktop reported OK but not built; autostart -> `lead` (no
  Vulkan library), menu entry -> `runtime` (16:53 build). A login start will not re-import v1 (`migrated_from_v1` is set).
- The Debian 12 package build failed at 22:01: its Vulkan headers lack `vk::LayerSettingEXT`, which ggml-vulkan needs.
- 22:20: Debian 12 packages exist (deb 34.6 MB, rpm 34.6 MB, AppImage 125 MB, glibc 2.34). Still owed by the Linux package unit:
  1. `build-linux.sh` has not passed end to end: the full run failed at the AppImage, which was then bundled separately.
  2. `verify-linux.sh` has no rpm rules, so "rpm passes every check" is unproven until the Fedora install.
  3. The local install test only checks that packages install and libraries resolve; the step that starts the app was removed.
  4. The AppImage limit was raised from 120 to 130 MB (`6f21b6e`). Accepted: the bundled browser engine is most of it.

## Design: waiting on the operator (22:32); the plan uses these defaults until they answer
- Black/white buttons instead of green; body font Atkinson Hyperlegible Next
  instead of Inter; no live text in the pill (changed on 2026-12-25, see the end).
- 22:29: deb installs on clean Debian 12 and Ubuntu 24.04, rpm on Fedora, all libraries resolve. The app was not started.

## Decided by the operator (22:40)
- Look: **Sky**, not Curtain. Full mockup in `/data/voiceflow-v2/redo/sky/`. It overrides the Curtain direction in design.md;
  that file's pages, flows, words and states stay.
- Sounds: **Orbit**, `/data/voiceflow-v2/redo/sounds/deep-orbit/` (stereo; made by `surround.py`).
- 22:41 "go on all of the rest": every default above is approved (recordings kept a day even when failed or cancelled, uinput rule
  in deb/rpm, Linux and Windows first with Mac as beta, SignPath, 15 min model unload, crash text to history, black/white
  buttons, no live text in the pill, which changed on 2026-12-25, see the end). Money still needs a separate yes. Font: Jost everywhere, as in Sky (the logo font the
  operator asked for earlier); not Atkinson.
- Done 22:43: autostart and menu entry -> `target/vulkan/debug/voiceflow` (old files in `redo/login-backup/`); 16 merged target
  folders deleted. `du` said about 300 GB, but they were btrfs reflink copies: `df` gained 35 GB. Measure with
  `btrfs filesystem du -s` (exclusive), not `du`. `lead` and `runtime` (45 GB exclusive) are now unused; not deleted.
- Sky mockup checked 22:46: text contrast 5:1 or better on 8 screens, light and dark (`sky/contrast.mjs`). Not yet run in WebKitGTK.

## Dictation loop: read and checked by the coordinator (22:50)
- Confirmed: live log shows 2,186 to 2,285 ms on every recent paste; the safe snippet gives a release in all key orders (`results.txt`).
- **Do not hand the operator the "do today" snippet alone.** They press once to start and again to stop, and said they like it. With
  real releases and today's reducer, a tap would stop at once and they would have to hold the keys for minutes (longest take 3 min 18 s).
- First dictation unit must therefore ship together: (1) binds that deliver a release; (2) a short tap latches, a long press is
  hold-to-talk, and a second press ends a latched take; (3) the paste waits for the real release of that second press. Tests: tap-tap,
  hold, and a slow second press (400 ms) must all paste text, never an escape code.
- Defaults for its three questions: window changed after release -> old window on Hyprland, otherwise clipboard with a message; a
  Bluetooth mic the system picked -> use the laptop mic and say so once; keep Ctrl+Super for this operator.
- Aurora (22:55): the operator rejected the ray-shaped aurora as "spikey" and sent a reference picture: wide silky ribbons, green to
  teal to blue to violet, on deep indigo. `sky/aurora.js` now draws four folds that part and cross; loudness only widens and
  brightens them, smoothed. The old version is in `sky/spiky/`. Never draw loudness as bars, rays or a waveform.

## After the build started (2026-12-24)
- The operator approved the wide-ribbon aurora in `sky/aurora.js`.
- The final speech-model report is in (`answers/models.md`). Keep Nano Q8, language Auto, style verbatim. The comparison with other
  models was cut short, so nothing may claim it beat them. Never drop a take because of the speech gate. Learning asks first and
  never learns an everyday word.

## Decided by the operator (2026-12-25): live words in the pill
- The pill shows the last few words while they talk. This replaces "no live text in the pill" above and in `answers/design.md`.
  In their words: "I really liked the previous version of V2 where I could actually see the results getting transcribed live. Even
  if I see just a few words in the aurora being transcribed, or moving further behind or something, that would be good. It's an
  interactive bit where I get to see that whatever I'm saying is getting converted into some kind of words and it's working."
- It is a sign that VoiceFlow hears them, not a place to read the text. New words come in clearly, older ones go back into the
  light and fade. A word that was shown never changes.
- The words cost the text nothing: it is the same byte for byte, and comes as soon after the release. They are never pasted, stored,
  copied or logged. A computer that is too slow shows the light alone.
- One switch in Settings, "Show words while I talk", on by default. It is for people who share their screen.
- The faults that `answers/design.md` found in the old live text stay away: the end is never cut off and nothing is said twice.
