# The dictation loop: key press to text in the target app

Labels: **[M]** measured here, **[S]** sourced (file:line or URL), **[G]** guess. Raw evidence is in `dictation-loop/`.
Prototype: branch `q-dictation-loop`, not pushed: `b5ebd80` failing tests, `109584e` fix, `d39322c` paste experiment.

## 1. Verdict, by what a user feels
1. **The key release never arrives on this machine. That one fault causes the 2 s delay, the 18-minute hold and "hold acts as a toggle".** VoiceFlow's own Settings page hands out the bind that loses it (`vf-platform/src/report.rs:148`).
2. **The app says "Pasted" when nothing, or the wrong text, landed.** Reproduced: another app's copy pasted instead, text sent to another window, and a paste eaten by a held modifier. The 2 s wait makes the first two far likelier.
3. **The always-open mic keeps the operator's Bluetooth headset in headset mode all day**, so all music and calls play through the low-quality codec, even while VoiceFlow is idle.
4. **Silence, a dead mic and missed speech all look the same: nothing.** Each needs its own message and a retry.
5. After the fix, release to text is about 165 ms, or the speech tail if that is longer. Today it is about 2.3 s.

## 2. Answers
### Q1. The 2 s delay
**Cause [M].** The operator's config binds `CTRL + Super_L` twice, press and `release = true`. I ran the real Hyprland 0.56.2 binary in a sandbox (no screen, input device, D-Bus or host socket), pressed keys on a virtual keyboard in the order a physical one reports them, and logged what a shortcut client receives (`hypr-repro/results.txt`):

| Binds | Super up first | Ctrl up first | Key chord (Super+F9) |
|---|---|---|---|
| Operator's two Lua binds | press, **no release** | press, **no release** | press, release ×2; none if Super goes up first |
| `vf-input` Lua snippet (release mask `CTRL + SUPER`) | press, release | press, **no release** | not run |
| Lua, release bind with `ignore_mods` | press, release | press, release | press, release in both orders |
| hyprlang `bind` only | press, release | press, release | press, release |
| hyprlang `bind` + `bindr` (our snippet) | press, release ×2 | press, release | **press ×2**, release ×2 |
| `vicinae_hotkey_v1`, no user config | press, release | press, release | press, release |

Why [S]: when Super goes up, Hyprland still counts it as held, so the mask is CTRL+SUPER and a `CTRL` bind does not match (`KeybindManager.cpp:642`, `devices/Keyboard.cpp:31-42`, tag v0.56.2). hyprlang's `global` skips that check; a Lua bind is registered as `__lua` and is not recognised as `global` until after its first dispatch.

**Chain in our code [S]:**
1. The user presses again to stop, so the app sees `Pressed, Pressed`.
2. The watchdog turns the second into `Released, Pressed` (`watchdog.rs:40`).
3. `HoldUp` ends the recording. `HoldDown` is refused as busy, but `core.rs:423` has already set `hold_down = true`.
4. Nothing clears it. `wait_modifiers` runs to its 2 s cap, then sleeps 150 ms (`pipeline.rs`, `wait_modifiers`).

**Reproduced [M]:** `lost_release_delivers_at_once_when_the_second_press_ends_it` replays those events through the real watchdog, router, reducer and output pipeline: **"deliver took 2.151657515s"**. The live app logged 2,157 to 2,285 ms on the 12 deliveries I read. With the fix the test passes (`tests-before.txt`, `tests-after.txt`).

**Every place `hold_down` changes (`core.rs`):**

| Line | Event | Fault |
|---|---|---|
| 423 | Hold pressed | Set even when the reducer refuses the press |
| 427, 438 | Hold or language released | Only runs if a release arrives |
| 432 | Language pressed | After a lost release the language override is never armed again |
| (none) | `ptt stop`, cancel, error, rebind | Never clears it |

**Second bug found [M]:** hyprlang users with a key chord get two presses, so every hold starts and stops at once. Test: `doubled_edges_are_one_hold`.
**Would change my mind:** the live log at debug level showing a `Released` edge. I did not touch the live app to check.

### Q2. Stuck holds, and a stop that always works
**How it stuck [M mechanism, G for that incident]:** no release arrives and no code limits a hold, so recording runs until another press or `ptt stop`. I could not read that run's log. Other ways to lose a release: the session locks (Hyprland skips non-`locked` binds, `KeybindManager.cpp:657`), a submap change, a shortcut inhibitor, a keyboard unplugged mid-hold, the portal restarting, or a second VoiceFlow: xdph hands the shortcut to the newest session (`GlobalShortcuts.cpp`, `registerShortcut`, xdph 1.4.1).

**Design: a release is only one of several ways a take ends.** The take owns this state; `hold_down` is deleted.

| # | Ends the take | Then |
|---|---|---|
| 1 | Release edge | Paste |
| 2 | Any second press of the hold key (over 100 ms after the first; closer is one press reported twice) | Paste, and never start a new take |
| 3 | Physical check says the chord is up for 200 ms (Windows, macOS, X11, evdev) | Paste |
| 4 | Esc where the backend allows it, tray "Stop", `ptt stop` | Paste on stop, discard on cancel |
| 5 | Lock, suspend, or the hotkey backend dies | Transcribe, **save to history, do not paste** |
| 6 | 30 s with no speech | Pill says "Still listening. Press to finish"; at 60 s same as 5 |
| 7 | 30 minutes | Same as 5, with a warning at 28 |

Rule: **only a user action may paste.** An automatic stop never types into whatever has focus. Row 6 uses the VAD already running; row 7 is the backstop when a TV keeps the VAD busy. The operator's longest take today was 3 min 18 s [M], so neither limit cuts real use.
**Physical check:** Windows `GetAsyncKeyState`; handy-keys 0.3.6 already uses it to reconcile after lock [S `windows/listener.rs:188`]. macOS `CGEventSourceFlagsState`, also already used [S `macos/listener.rs:321`]; whether it needs a permission is unverified. evdev `EVIOCGKEY`; handy-keys handles `SYN_DROPPED` and unplug [S `linux/listener.rs:34`]. X11 `XQueryKeymap`; our `x11.rs` has no such check, so add it. Wayland offers none without `input` group access, hence rows 2, 6 and 7.

**Default backend**

| Desktop | Default | Why | Fallback |
|---|---|---|---|
| Hyprland 0.56 | `vicinae_hotkey_v1` | No config, release in every order [M] | Portal bind with `ignore_mods` |
| Hyprland ≥ 0.57, niri `main` | `xx_hotkey_v1` with a **key chord** | No config. Modifier-only triggers became taps in 0.57 for both protocols [S `hotkeys/Hotkey.cpp` `isTap`] | Portal bind |
| KDE | Portal | Real press and release [S research 04 §1.1] | evdev if readable |
| GNOME | Portal, press-to-toggle | Chords may never send a release [S research 04] | evdev; hold only on a single key such as F9 |
| Sway, i3 | Compositor bind to `ptt start/stop` | Has `--release` | evdev |
| COSMIC, niri 26.04 | Compositor bind, toggle | No release available | evdev |
| X11 | XInput2 raw + `XQueryKeymap` | Any chord, no permission | none |
| macOS | Listen-only event tap | Needs only Input Monitoring [S research 05] | Carbon hotkey |
| Windows | Low-level hook + `GetAsyncKeyState` | Any chord | Raw Input |

evdev is never the default on Wayland: it can read every keystroke and needs a group change. The hotkey protocol refuses a chord the compositor config already uses [M], so the app must show that reason and offer to use the existing bind.

Safe Hyprland Lua snippet [M: released in every order, `h-safe-snippet.lua`]. `non_consuming` stops the release bind swallowing the key elsewhere. The second line, for pressing Super before Ctrl, was measured in `d-ignoremods.lua`:
```lua
hl.bind("CTRL + Super_L", hl.dsp.global("io.github.infiniv.VoiceFlow:hold"), {})
hl.bind("SUPER + Control_L", hl.dsp.global("io.github.infiniv.VoiceFlow:hold"), {})
hl.bind("Super_L", hl.dsp.global("io.github.infiniv.VoiceFlow:hold"), { release = true, ignore_mods = true, non_consuming = true, transparent = true })
hl.bind("Control_L", hl.dsp.global("io.github.infiniv.VoiceFlow:hold"), { release = true, ignore_mods = true, non_consuming = true, transparent = true })
```

### Q3. Did the text land?
**What really happens [M]:** real `vf-output` into a real `foot` in the sandbox, `Delivery::Pasted` reported every time (`landed-run2.txt`, two runs, same result):

| Disturbance | Terminal received |
|---|---|
| None (30 per run) | The text; bytes arrive 1 to 2 ms after `deliver()` returns |
| Another app copies during the modifier wait | **The other app's text** |
| Focus moves during the wait | Nothing. **The other window got it** |
| Ctrl+Super still held | An escape code, no text |
| Same, but through Hyprland `send_shortcut` with a window | The text |
| Target frozen 1.8 s, or 0.5 s late with a clipboard manager running | **Nothing**; clipboard already restored |

**Suspects for "different text in the target":**

| Suspect | Finding |
|---|---|
| Clipboard changed while waiting | **Proven.** `pipeline.rs:71` sets the clipboard *before* the 2 s wait and never checks it still owns it |
| Focus change | **Proven** |
| Early restore | On Hyprland a late target gets nothing, not old text [M, foot only]. On X11, Windows and macOS, `arboard_clip.rs` restores at 1.5 s whether or not anyone read, so a late target gets the **old** clipboard [G from code; Handy #502 reports exactly this, research 04] |
| Clipboard manager | Its read counts as the target's and triggers an early restore [S `clip.rs`, `Send` handler]. My test could not separate this from the target being late, so it stays likely, not proven |

I can't say which one hit the operator that day; the first two fit a 2 s window.
**Also found:** Hyprland sends PRIMARY to the window under the **pointer**, not the focused one [S `PrimarySelection.cpp:294-305`, same in 0.57.2]. A stock `foot` maps Shift+Insert to PRIMARY and got nothing in the sandbox [M]. The operator's `foot` remaps it to CLIPBOARD, which hides this. So Shift+Insert is a bad universal default: use **Ctrl+Shift+V for known terminals, Ctrl+V elsewhere**, and stop writing PRIMARY.

**Signals per platform**

| Platform | Who read the clipboard | Focus identity | Text check |
|---|---|---|---|
| Wayland | Time and type only, never who | Hyprland window address; app id elsewhere | AT-SPI, if the app exposes it |
| X11 | The requesting window (`SelectionRequest`) | Window id | AT-SPI |
| Windows | Delayed rendering: the reader holds the clipboard open during the render request [S [Old New Thing](https://devblogs.microsoft.com/oldnewthing/20220609-00/?p=106731)]; mapping it to a process is [G] | HWND + process | UI Automation |
| macOS | A lazy provider tells when, not who [G] | Process + focused element | Accessibility API |

Accessibility gives certainty only in some fields. Terminals and many Electron apps expose little [S research 05, 07], and terminals are our first audience. Use it to upgrade an answer, never as a requirement.

**Delivery sequence**
1. At release, record the target window. A change *during* the hold is fine: people click into a field while talking.
2. Wait for the hand to leave the keys (Q5). Then, back to back: check the window is unchanged, set the clipboard, let managers' reads settle (up to 20 ms), confirm we still own it, send the chord. On Hyprland use `send_shortcut` with the window address.
3. Wait for a read after the chord.

| Outcome | Evidence | User sees | Clipboard |
|---|---|---|---|
| Landed | Right window read it, or accessibility confirms | Normal finish | Restored 100 ms after the read |
| Sent (unknown) | A read, but reader not identifiable | Normal finish; history says "Sent" | Restored |
| Not landed | No read in 1.5 s, focus changed, ownership lost, chord failed | "Not pasted. Press the paste key", stays 6 s | **Text stays**; the old contents are not restored |

"Unknown" never claims success, never retries by itself (that would paste twice), and is always one key from recovery through paste-last. Restore must also keep images: `arboard_clip.rs` saves only text, so a copied image is lost on X11, Windows and macOS [S].

### Q4. The takes that end as "0 characters"
Today `dictation.rs:175` drops them with no row and no audio; `SttFailed` loses audio too. Decision 2 fixes the base rule: **every take over 300 ms is written to disk while recording and kept about a day.** Retry runs without VAD, and with the accurate model if installed.

| Case | How to tell | User sees | Kept |
|---|---|---|---|
| Accidental tap | Under 300 ms and no speech | Pill fades, no sound | Nothing |
| Silence | Live signal, VAD max under 0.2 | "Didn't hear anything" | Audio, 1 day; row hidden under "Empty takes" |
| Muted or wrong mic | All samples zero, or level under -70 dBFS throughout | **During** the hold, after 1 s: "No sound from <mic>" + "Switch mic" | Same |
| Bluetooth waking up | Zeros at the start, then signal | Pill stays grey "Waking <headset>", turns live on real sound | Audio |
| VAD missed speech | Text empty but level or VAD (0.2 to 0.5) suggests voice | Automatic decode without VAD first. If still empty: "Couldn't make that out" + Retry | Audio + visible row |
| Mic gone | Stream error or no samples for 300 ms | "Microphone disconnected"; what was heard is transcribed | Audio + row |

Thresholds are [G]; set them from the kept takes. Two more faults in the code [S]:
- **A short last word can vanish.** After a cut, a tail with under 250 ms of speech is not decoded (`worker.rs:56,167`), so a final "yes" is lost. Decode it if any frame passed 0.5.
- **An unplugged mic stays dead.** Stream errors are only logged (`capture.rs:124`), nothing reopens it, and `begin` records nothing while the pill looks normal (`Capture::None`).

### Q5. Latency, release to visible text
| Stage | Now | Target |
|---|---|---|
| Key up to event in app | Unmeasured; never arrives here | 5 ms [G] |
| Last audio | Cut at once; loses what is still in the audio buffer, up to 43 ms at a 2048-frame block [G from config] | Keep recording 80 ms, inside the hand-off wait |
| Decode tail | p50 136 ms, max 639 ms (12 live takes, GPU, busy machine) [M] | p50 100 ms |
| Rules | 6 to 8 ms (2 takes) [M] | same |
| Modifier wait | **2,000 ms** | 0, or what is left of the hand-off |
| Grace | 150 ms after the text is ready | 0, same |
| Clipboard + chord | p50 13 to 17 ms [M] | 15 ms |
| Terminal receives | 1.5 to 1.7 ms after that (p50) [M] | same |
| **Total** | **about 2.3 s** | **p50 165 ms, p95 400 ms** (GPU) |

**Is the 150 ms grace needed?** The protection is: a held Ctrl+Super broke the paste [M]. The placement is wrong. It should count from the **key release**, not from when text is ready, so the decode usually hides it. With a physical check, wait only until the keys are up. With Hyprland `send_shortcut`, skip it. The LOG's p50 of 175 ms was honest for a path that never had a held key.
**Measuring without the desktop:** `hypr-repro/land.sh` runs real compositor, clipboard, injector and terminal in a sandbox and times bytes in the terminal. Extend it with the hotkey client and a WAV mic to cover key-up to text. In the live app, log per take: release, last sample, decode done, chord, first read. The operator's own use then gives real numbers.
One of 30 no-grace pastes never showed up within 2 s in the first run, none in the second. Unexplained; the build unit must run 200.

### Q6. Pill lifetime
**Keep it alive from startup until the setting is turned off.** `4b85079` already does this, and `overlay_follows_settings_not_phases` guards it. Live cost: the web process holds 47 MB PSS, 18 MB of it private and dirty [M, after some was swapped]; an earlier run measured 22.5 MB anonymous. That is worth paying to never miss a press.
Remaining gap: a page that loads late (setting switched on, web process crash) never asks for the current phase, because `overlay/main.ts` only listens. It must fetch the phase after subscribing, and the app must rebuild the window if the web process dies. If the design work moves the pill to a native surface, this cost goes away.

### Q7. Closing the mic when idle, without clipping the first word
**Today's cost [M]:** the headset is in `headset-head-unit` whenever VoiceFlow runs (checked at 21:16 and again after 22:44). WirePlumber switches because a recording stream exists [S `wireplumber.conf:956`]. macOS and Windows show a permanent mic indicator [S research 05].

| Option | First word | Privacy light | Headset sound | Verdict |
|---|---|---|---|---|
| Always open | Safe | Always on | Bad all day | Only where nothing else works |
| Open on press | Lost if speech starts before the mic | Off | Good | Default where proven |
| Stay open 60 s after a take, then close | Safe in bursts, then as above | Mostly off | Recovers | Add to the row above |

**Per device**

| Device | Policy | Why |
|---|---|---|
| Built-in, USB | Close 60 s after the last take, once proven on that device | Private PipeWire with a virtual mic gave first sample at p50 59 ms, p95 108 ms, including starting `pw-record` (n=20) [M]. Real hardware is not measured: project rules forbid opening the operator's devices |
| Bluetooth, chosen by the system | **Don't use it.** Pick the built-in or USB mic and say so once | Wispr Flow gives the same advice [S [docs](https://docs.wisprflow.ai/articles/6901148133-transcription-suddenly-got-worse-or-feels-less-accurate)] |
| Bluetooth, chosen by the user or the only mic | Stay open; the condition wins. Say "Keeps <headset> in call quality" beside the choice | WirePlumber waits **500 ms before it even starts** switching [S `autoswitch-bluetooth-profile.lua`, `PROFILE_SWITCH_TIMEOUT_MSEC`], then the link must come up. macOS and Windows timing unverified |

**The measurement that proves it.** Two times per take, both from the key press:
- `open`: when the first real sample (not digital zero) arrives.
- `onset`: when the VAD first hears speech. It is negative if the person was already talking.

A word is clipped when `onset < open + 50 ms`. The proof has two parts:
1. **Bench at onboarding,** while the mic test runs: open the device 10 times and take the worst `open`.
2. **Shadow mode:** keep the mic open for the first 50 takes and log `onset`. Replay each kept take with the first `open` ms (minus the ring) removed, and compare the first word. This shows what closing *would* have lost, without losing it.
**Close only if 0 of 50 would be clipped.** Zero in 50 still allows up to 6% (95% confidence), so the guard stays on: the first take where speech is already under way at the first sample puts that device back to always open and logs why. The pill and start cue must fire on the first real sample, not on the press.
**Would change my mind:** built-in devices with a worst `open` over 150 ms. Then the ring wins and the mic stays open.

## 3. Keep, change, delete
| Module | Call | Reason |
|---|---|---|
| `vf-core/dictation.rs` | Change | A pure reducer is right. Add stop reasons, targets, outcomes; second press ends a hold |
| `vf-input/watchdog.rs` | Change | Keep GNOME repeat handling; drop the invented `Released, Pressed` |
| `vf-input/x11.rs` | Change | Add `XQueryKeymap` and restart on error |
| `vf-input/snippet.rs`, `report.rs:148` | Change | One generator; both emit binds that lose releases |
| `vf-output/pipeline.rs` | Rewrite | Wrong order, no ownership or focus check, no outcome |
| `vf-output/restore.rs`, `linux/clip.rs` | Keep, extend | Timing logic is sound; report reads, drop PRIMARY |
| `vf-output/arboard_clip.rs` | Replace on Windows, macOS, X11 | Text only, blind 1.5 s restore |
| `linux/typing.rs`, `Typer`, `OutputMode::Type` | Delete | Decision 3 |
| `vf-audio/capture.rs` | Change | Keep the ring; add open and close, error recovery, trailing audio |
| `portal.rs`, `matcher.rs`, `windows.rs` overlay lifetime | Keep | Behave as specified |
| `core.rs` `hold_down`, `command_next` | Delete | Shared flags outside the actor caused Q1 |
| `runtime.rs:201` `log::info!("phase {phase:?}")` | Change | Writes the dictated text to the log when cleanup is on |

## 4. Build units
Each check fails today unless noted.

| # | Unit and files | User gets | Check |
|---|---|---|---|
| 1 | **Edges and stops:** `watchdog.rs`, `dictation.rs`, hotkey loop in `core.rs` | 2 s back on every take; no stuck holds | The two tests in `b5ebd80`; a table test with one row per stop in Q2; a take with no edges ends by itself and does not paste |
| 2 | **Correct Hyprland binds:** `snippet.rs`, `report.rs` | Copy-paste setup that works | `run.sh` on every generated snippet, all key orders: one press and at least one release |
| 3 | **Hotkey protocols:** new `vf-input/src/wl_hotkey.rs`, `facts.rs` | Works on Hyprland with no config | Same harness, no binds |
| 4 | **Physical key check:** `x11.rs`, Windows, macOS | Lost releases heal in 200 ms | Fake key-state source: edge dropped, take ends within 300 ms |
| 5 | **Delivery:** `vf-output/*` | Right window or an honest message | `land.sh` table: every disturbed row gives the text or "Not landed", never `Pasted`; 200 clean pastes, 0 lost |
| 6 | **Mic life:** `vf-audio/capture.rs`, `devices.rs` | Headset quality back; light off when idle | Fake device with a set open delay: 0 clipped words, device reverts to open after one clip; unplug mid-take keeps the audio |
| 7 | **Empty takes:** `runtime.rs`, `worker.rs`, store row states, pill messages | A reason and Retry | One WAV per Q4 row (zeros, room noise, quiet speech, 200 ms tap, "…yes" ending): expected message and kept file. Needs decision 2's storage |
| 8 | **Overlay sync:** `overlay/main.ts`, `windows.rs` | Pill never stale | Vitest: page loaded mid-recording shows recording |
| 9 | **Timing log and e2e gate** | Speed stays fixed | Key-up to terminal in the sandbox: p95 under 400 ms, any single paste over 1 s fails |

Unit 1 goes first and alone; its prototype is `109584e`. After it, 2, 3, 4, 5, 6 and 8 can run in parallel (2 and 3 share the sandbox harness). 7 follows 1 and the storage unit. 9 comes last.
CI note: the sandbox needs a GPU render node and Hyprland, so units 2, 3, 5 and 9 run on this machine or a self-hosted runner. Units 1, 4, 6, 7 and 8 run on all three systems.

**Do today, before any build:** replace the operator's two binds with the snippet in Q2. It should remove most of the delay without a new binary, since a real release clears the flag; the 150 ms grace stays.

## 5. Cut list
- **Remove:** Type mode and its fallbacks, command key, PRIMARY writes, Shift+Insert as the universal default, `hold_down`, the 2 s modifier wait.
- **Rejected:** evdev as a Wayland default (reads all keys); pasting again by itself when unsure (double text); a short hard cap on holds (long prompts are the point); needing accessibility to confirm a paste (fails in terminals); restoring the clipboard on a fixed timer; opening the mic on the first modifier.

## 6. Questions for the operator
| Question | Default |
|---|---|
| If you switch windows between release and paste, paste into the old window, the new one, or neither? | Neither: keep it on the clipboard and say so. On Hyprland, into the old window |
| May VoiceFlow ignore a Bluetooth mic the system picked and use the laptop's? | Yes, with a one-time note |
| From Hyprland 0.57, Ctrl+Super cannot be held without a config bind. Offer a key chord instead? | Yes for new users; keep Ctrl+Super where the bind exists |

## 7. Not verified
Windows and macOS behaviour; real built-in, USB and Bluetooth open times; the key-to-app delay through the portal; that the safe snippet also works through the real portal (tested with a direct client); the Q1 fix in the live app; GNOME, KDE, Sway and niri rows (from research 04).
