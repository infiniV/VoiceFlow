# 05 — macOS and Windows platform integration (VoiceFlow v2)

Research date: 2026-12-24. Scope: macOS 14 / 15 / 26 (plus the shipping macOS 27.3, which changes the
permission model), Windows 10 22H2 and 11 on x64 and ARM64. Rust first, other languages noted.
Citations are `[Mx]` / `[Wx]` / `[Hx]` keys resolved in "Sources" at the end (URL + date). Crate dates
are the crates.io `updated_at` values on 2026-12-24. Items marked **(unverified)** come from my own
knowledge or one community report and need a test on real hardware before the plan relies on them.

## 0. Findings that should change the plan

1. **macOS 27.3 (released 2026-12-14) split "Accessibility".** Apps that post keystrokes or read other
   apps' UI now get **"System & App Protection Override"** (SAPO). The user either picks
   "Bypass System Protections" (strong warning, password) or "Choose Apps" (per target app, "Ask First"
   or "At Any Time"). "Accessibility" is now only for assistive tech with an Apple entitlement [M3][M4][M5].
   Grants made before 27.3 keep working. Handy's onboarding broke on this change: the app never appears
   in the list [H7]. **Auto-paste must be optional, and the app must still work in a copy-to-clipboard
   mode** [H8].
2. **Use a listen-only CGEventTap for the hotkey. That needs only Input Monitoring, not Accessibility.**
   Apple DTS: Input Monitoring is exactly `.listenOnly`. A read-modify `defaultTap` needs the separate
   `PostEvent` privilege [M1]. An active tap also carries two documented risks. Revoking the permission
   while it runs hangs all input system-wide on 15/26/27 [M2][H1281]. It also swallowed mouse
   buttons 4/5 in Handy [H1758].
3. **Under SAPO "Choose Apps", post Cmd+V to the *session* tap, not the HID tap.** Posts at the HID tap
   (what `enigo` does) were dropped in chosen apps on 27.3. Posts at the session tap arrived (Handy
   PR #2747, open) [H6].
4. **Meeting system audio on macOS: use Core Audio process taps, not ScreenCaptureKit.** Taps ask only
   for "System Audio Recording Only" [M15]. ScreenCaptureKit needs full Screen Recording and re-prompts
   monthly on 15+ [M18]. There is no public API to check or request the tap permission. A denied tap
   delivers silence [M15][M19].
5. **Windows: every keystroke path is blind to elevated windows** unless the app has `uiAccess`.
   `SendInput` fails silently under UIPI [W3]. Low-level hooks and raw input don't see input sent to
   higher-integrity windows [W4]. Detect an elevated foreground window and fall back to
   "copied — press Ctrl+V", as Handy does [H16].
6. **Windows loopback must open in shared mode at the device mix format** [W7]. This is the general form
   of v1's "native channel count" fix. Handy also found that forcing F32 on the mic gives silent buffers
   on Realtek [W15].
7. **DirectML is in maintenance mode.** Windows ML (ORT plus vendor EPs: QNN, OpenVINO, VitisAI,
   NvTensorRtRtx) needs **Windows 11 24H2+** [W10][W11]. On Windows 10 22H2 the GPU choices are Vulkan
   (whisper.cpp) or legacy DirectML. Consumer ESU for Windows 10 now runs to 2027-10-12 [W14].
8. **Azure Artifact Signing (formerly Trusted Signing) accepts individuals only in the US/Canada**
   (organizations: US/CA/EU/UK). No certificate bypasses SmartScreen any more, EV included, since 2024
   [W12]. Other routes for an individual outside the US/Canada: an OV certificate, SignPath Foundation
   (OSS), or the Store (MSIX, re-signed free) [W12].
9. **Signing identity must stay stable on macOS.** TCC grants are bound to the designated requirement.
   Ad-hoc or changed identities lose Input Monitoring, Accessibility and audio grants on every update
   [M25].

## 1. macOS capability table

| Capability | Recommended API (min OS) | Fallback | Permission | Library (Rust first; last release) | Gotchas |
|---|---|---|---|---|---|
| Hotkey press + release, incl. modifier-only (Ctrl+Opt) | `CGEventTapCreate(kCGSessionEventTap, kCGHeadInsertEventTap, kCGEventTapOptionListenOnly, KeyDown/KeyUp/FlagsChanged)` on its own run-loop thread (10.15+ for the TCC split) [M1] | Carbon `RegisterEventHotKey` for keyed combos. Needs no permission and survives Secure Input; it is Handy's shadow path [H-si]. `NSEvent.addGlobalMonitorForEvents` is listen-only and also gated by TCC | **Input Monitoring** (`CGPreflightListenEventAccess`/`CGRequestListenEventAccess`, 10.15+) [M1] | `objc2-core-graphics`/`core-graphics` 0.25.0 (2025-05-27); `handy-keys` 0.3.6 (2026-12-04, uses a *blocking* tap, so it needs Accessibility) [H-hk]; `rdev` 0.5.3 (2023-06-26, stale; Handy uses the rustdesk fork); `global-hotkey` 0.11.0 (2026-12-03, Carbon, no release event on all platforms **(unverified)**); `tauri-plugin-global-shortcut` 2.4.1 (2026-10-14). Swift: KeyboardShortcuts. Electron: `globalShortcut` has no key-up | Listen-only cannot swallow the key. That's acceptable for modifier-only combos, but keyed combos leak a character. Secure Event Input (password fields, Terminal "Secure Keyboard Entry") stops KeyDown/KeyUp reaching taps while FlagsChanged keeps flowing, so modifier-only combos keep working [H-si]. Re-enable the tap on `kCGEventTapDisabledByTimeout`. `CGRequestListenEventAccess` showed no prompt on 15.8.3 / 27.3b2 in one test [M1]. Tear the tap down when the grant is revoked [M2] |
| Fn / Globe hold | Same tap: FlagsChanged with `kCGEventFlagMaskSecondaryFn` (keycode 63) [M-fn] | Offer Right-Option / Ctrl+Opt as default | Input Monitoring | as above | Works only on Apple keyboards (Handy docs PR #1926) [H-fn]. The system Globe action (emoji / dictation / input source) also fires, so the user must set Keyboard > "Press 🌐 key to: Do Nothing" **(unverified wording on 26/27)**. Synthetic Fn flags don't match the real HID usage [M-fn] |
| Text injection (default) | Write NSPasteboard, then post Cmd+V via `CGEventPost(kCGSessionEventTap, …)`. Resolve the V keycode from the current layout (`UCKeyTranslate`) and wait until the hotkey modifiers are physically released [H-in][H2051] | (a) `CGEventKeyboardSetUnicodeString` typing, in chunks of ≤20 UTF-16 units, never splitting a surrogate pair [M10]; (b) AX: set `kAXSelectedTextAttribute` on the focused element; (c) copy-only + toast "Press ⌘V" | ≤26: **Accessibility** (posting = `PostEvent`). 27.3+: **SAPO**, "Choose Apps" per target or "Bypass" [M1][M4] | `objc2-core-graphics`, `objc2-app-kit` 0.3.2 (2025-10-04), `arboard` 3.7.0 (2026-10-15), `enigo` 0.6.1 (2025-08-28; HID tap, dropped under Choose Apps [H6]) | Restoring the clipboard after a fixed delay races the target. Handy's fix publishes a *lazy promise* (`declareTypes:owner:`) and restores after the reader's `provideDataForType` callback plus a 200 ms quiet period, only if `changeCount` is unchanged, with an 8 s cap [H-ptx]. Mark the item `org.nspasteboard.TransientType`/`ConcealedType` so history tools skip it; Tahoe's Spotlight clipboard history reportedly honours this [M12]. Restoring an image turned it into TIFF in Handy [H2651]. Under "Ask First" the first paste is lost behind the macOS prompt [H6] |
| Which injection works where | Paste suits Electron, browsers and terminals best. Typing garbles in Citrix and HID/scancode targets [H2609]. AX insertion works in native Cocoa fields | — | — | — | Electron exposes its AX tree only after `AXManualAccessibility` is set on the app element [M11]. Some Chromium apps use `AXEnhancedUserInterface`, and Outlook/Teams expose nothing [M11]. AX insertion is unusable in terminals **(unverified)**. `CGEventKeyboardSetUnicodeString` is "always problematic" per DTS [M10] |
| Overlay (no focus steal, all Spaces, over full-screen, click-through) | `NSPanel` with `styleMask = [.borderless, .nonactivatingPanel]`, `canBecomeKey=false`, level `.statusBar` (or `.floating`), `collectionBehavior = [.canJoinAllSpaces, .fullScreenAuxiliary]`, `ignoresMouseEvents=true`, shown with `orderFrontRegardless` [M13] | Plain NSWindow at `.floating` level. It activates the app on order-front and can pull the user out of a full-screen Space [M13] | none | `tauri-nspanel` 2.1.1 (2026-10-08) [H-ov]; `objc2-app-kit`. Electron: `type:'panel'`, `showInactive()`, `setVisibleOnAllWorkspaces(true,{visibleOnFullScreen:true})`, `setIgnoreMouseEvents(true,{forward:true})` [W18] | Run as an accessory app (`LSUIElement`) or the Dock icon bounces. Handy shows Dock bouncing on 27.2 [H2132]. In Electron, levels from `floating` to `status` sit below the Dock [W18]. A 27.x WebKit full-screen bug is tied to `canJoinAllSpaces` (FB24577577) [M13] |
| Microphone | AVFoundation / Core Audio HAL. Request with `AVCaptureDevice.requestAccess(for:.audio)` | — | **Microphone**, `NSMicrophoneUsageDescription` + hardened-runtime `com.apple.security.device.audio-input` [H-ent] | `cpal` 0.18.2 (2026-08-16), `coreaudio-rs` 0.14.2 (2026-04-29) | Opening a Bluetooth mic switches AirPods to HFP, can steal them via Handoff, and has gone silent mid-recording [H646][H2472]. Offer "use built-in mic while on AirPods" |
| System audio (Meeting Mode R channel) | **Core Audio process tap**: `CATapDescription` (global, excluding own PID) → `AudioHardwareCreateProcessTap` → private aggregate device → IOProc. The header says 14.2; AudioCap documents 14.4+; cpal gates at >14.6 [M15][M16] | **ScreenCaptureKit** `SCStream` with `capturesAudio` (13.0+; mic capture in the same stream on 15.0+) [M17] | Taps: **"System Audio Recording Only"**, `NSAudioCaptureUsageDescription`, prompted on first tap start, no public check API [M15]. SCK: **Screen & System Audio Recording**, monthly re-prompt on 15+ [M18] | `objc2-core-audio` 0.3.2 (has `AudioHardwareCreateProcessTap`), `cidre` 0.30.1 (2026-11-13, `core_audio/hardware_tapping.rs`), `cpal` 0.18.2 (whole-device loopback only), `screencapturekit` 12.0.2 (2026-12-10). Swift: AudioCap sample, Recall's AudioTee | A denied grant gives all-zero buffers, not an error, so detect silence and send the user to Settings [M15][M19]. cpal loopback is whole-device only, and one project found it recorded the *mic* on headset outputs [M16]. To get one clock for stereo L/R, put the mic and the tap in the **same aggregate device** (drift compensation on the sub-device) instead of two streams **(unverified, design suggestion)** |
| GPU / NPU acceleration | whisper.cpp **Metal** (Apple Silicon) [M20]; optional **Core ML encoder on the ANE** (`WHISPER_COREML=1`, per-model `.mlmodelc`, slow first compile, Sonoma+ recommended) [M20] | Parakeet on the ANE via **FluidAudio** (Swift, CoreML) [M23]; **WhisperKit** (Swift, macOS 14+) [M22]; **MLX** (Apple Silicon only, macOS 14/15+, no x86) [M24]; ANEForge encoder (~2x over the Core ML encoder, new) [M20] | none | `whisper-rs` 0.16.0 (2026-03-12); `transcribe-cpp` 0.6.0 (2026-12-07, Handy's ggml wrapper, feature `metal`) [H-cargo]. FluidAudio/WhisperKit need a Swift→C ABI bridge (e.g. a static Swift lib with `@_cdecl`) | **Intel Macs: CPU only.** ggml-metal's shader compile hangs model load on some AMD GPUs (Handy #2340) [H-cargo]. The Core ML encoder doubles the model artifacts and needs Xcode tooling to build |
| Signing, notarization, arch | Developer ID Application cert + hardened runtime + `notarytool` (App Store Connect API key) + `stapler`, all in CI | — | — | `tauri-action` / `tauri-bundler` (handles `APPLE_*` env) [H27]; electron-builder `notarize` | Entitlements: Tauri needs only `device.audio-input` [H-ent]. Electron adds `cs.allow-jit` (+ usually `allow-unsigned-executable-memory`) **(unverified for current Electron)**. Accessibility, Input Monitoring, SAPO and audio capture have no entitlement, only TCC. Handy ships **separate arm64 and x64 DMGs**, not universal, because the backends differ (Metal vs CPU) [H27]. The updater must pick the arch. A stable identity is required [M25] |

## 2. Windows capability table

| Capability | Recommended API (min OS) | Fallback | Permission | Library (Rust first; last release) | Gotchas |
|---|---|---|---|---|---|
| Hotkey press + release, incl. modifier-only (Ctrl+Win) | `SetWindowsHookExW(WH_KEYBOARD_LL)` on a dedicated thread with its own message loop. The callback only enqueues and returns [W1] | Raw Input `RIDEV_INPUTSINK` (async, no hook timeout, cannot swallow; Microsoft prefers it for monitoring) [W1]. `RegisterHotKey` for keyed combos: press only, no key-up, so poll `GetAsyncKeyState` for release; no modifier-only combos; Win combos reserved for the OS; F12 reserved [W2] | none | `windows` 0.101.0 (2026-11-30); `handy-keys` 0.3.6 (LL hook, blocking) [H-hk]; `global-hotkey` 0.11.0 / `tauri-plugin-global-shortcut` 2.4.1 (RegisterHotKey); `win-hotkeys` (0xE8 masking) [W5] | A hook that exceeds `LowLevelHooksTimeout` (capped at 1000 ms since 1709) is **silently removed on Win7+** with no notification [W1]. Add a watchdog that re-installs it. Releasing Win alone opens Start: inject masking VK `0xE8` before Win-up, as AutoHotkey does [W5]. Suppressing keys "hijacked" other apps' binds (Discord PTT) in Handy [H1314]. Media keys were captured but not saved [H2726]. **No events while an elevated window has focus** unless `uiAccess` [W4] |
| Text injection (default) | Clipboard via **delayed rendering** (`SetClipboardData(CF_UNICODETEXT, NULL)`, receipt on `WM_RENDERFORMAT`), then `SendInput` Ctrl+V with VK/scancode, then restore once the sequence number is unchanged [H-ptx]. Add `ExcludeClipboardContentFromMonitorProcessing` / `CanIncludeInClipboardHistory=0` / `CanUploadToCloudClipboard=0` so Win+V history and cloud sync skip the transcript [W6] | `SendInput` with `KEYEVENTF_UNICODE` (VK_PACKET; send each surrogate as its own event). Then copy-only + toast | none (UIPI) | `windows`, `clipboard-win` 5.5.0 (2026-12-05), `arboard` 3.7.0, `enigo` 0.6.1 | **UIPI:** injection into a higher-integrity window fails, and "neither GetLastError nor the return value" says so [W3]. Check the foreground window's elevation first, as Handy does [H16]. `SendInput` doesn't reset held keys, so wait for the hotkey modifiers to come up or the app receives Ctrl+Win+V [W3][H2051]. IME: clipboard paste bypasses composition. VK_PACKET under an active CJK IME needs testing **(unverified)** |
| Elevated targets | Run as a `uiAccess="true"` app. That lifts UIPI for hooks, raw input and `SendInput` [W4] | Copy-only mode for elevated windows | Must be Authenticode-signed **and** installed in a secure location (Program Files), so a per-machine install | manifest | Rules out a per-user NSIS install. Worth it only if admin terminals are a core use case. Default: detect and fall back |
| Overlay | Layered popup: `WS_EX_NOACTIVATE \| WS_EX_TOPMOST \| WS_EX_TOOLWINDOW \| WS_EX_LAYERED \| WS_EX_TRANSPARENT`; show with `SW_SHOWNOACTIVATE`; re-assert `SetWindowPos(HWND_TOPMOST, SWP_NOACTIVATE…)` on every show [H-ov] | Tauri `focusable(false)`, `always_on_top`, `skip_taskbar`, `set_ignore_cursor_events(true)` [H-ov] | none | `windows`; Tauri 2.13.1 (2026-12-13) | Per-Monitor-V2 DPI: compute position in the *target* monitor's physical pixels. Converting through the window's current DPI misplaces it on cross-monitor moves [H-ov]. Honour the Accessibility "text size" scale (Handy #2759). Exclusive-fullscreen games cover any overlay. In Electron, `forward:true` mouse events stop while an elevated window has focus [W18]. Tray `E_FAIL` killed Handy's hotkey thread [H2408] |
| Microphone | WASAPI shared capture at the **endpoint mix format**, resampled to 16 kHz in-app | WASAPI with AEC (`wasapi` crate example) | Settings > Privacy > Microphone > "Let desktop apps access" (global toggle, not per app) | `cpal` 0.18.2, `wasapi` 0.28.0 (2026-11-28) | Forcing F32 gave digital silence on Realtek with Voice Clarity or after NVIDIA Broadcast was removed. Use the native format or RAW mode [W15]. Bluetooth HFP link-up loses the first 57–70% of audio [H2678] |
| System audio (Meeting Mode R) | **WASAPI loopback**: `IAudioClient::Initialize(SHARED, AUDCLNT_STREAMFLAGS_LOOPBACK)` on the render endpoint at **its mix format** (native channel count, as in v1). Event-driven loopback works on 1703+ [W7] | **Process loopback**: `ActivateAudioInterfaceAsync` + `AUDIOCLIENT_PROCESS_LOOPBACK_PARAMS`, `EXCLUDE_TARGET_PROCESS_TREE` with own PID (avoids recording VoiceFlow's own chimes) or `INCLUDE` for one app. Docs say "Windows 10 Build 20348"; OBS ships it on **Win10 2004+** [W8] | none | `wasapi` 0.28.0 (loopback + `record_application` process-loopback example) [W9]; `cpal` 0.18.2 (loopback by opening input on an output device; an unreleased explicit `build_loopback_stream` API is a breaking change) [M16] | Exclusive mode cannot loop back [W7]. With nothing playing, loopback delivers no packets, so fill gaps by device timestamp to keep L/R aligned **(unverified, known WASAPI behaviour)**. DRM streams are excluded [W7]. Process loopback gives silence if the target has no render stream [W8] |
| GPU / NPU acceleration | whisper.cpp **Vulkan** on x64 (Handy ships it with dynamic CPU backends) [H-cargo]; **CUDA** build as an optional NVIDIA download | ONNX Runtime: **Windows ML** (Win11 24H2+, EP catalog: QNN / OpenVINO / VitisAI / NvTensorRtRtx) [W11]; **DirectML** (maintenance mode, Win10 1903+) for Win10 [W10]. ARM64: CPU (NEON) | none | `transcribe-cpp` 0.6.0 / `whisper-rs` 0.16.0; `ort` 2.0.0-rc.15 (2026-10-19, still RC) | **ARM64: no Vulkan.** Adreno drivers are immature and `vulkan-shaders-gen` won't build under clang-cl, so Handy ships a static CPU-only ARM64 build [H-cargo]. Copilot+ NPU STT exists only in community apps (QNN Whisper, Parakeet on Hexagon) [W17]. The EP device list can change at runtime with driver/EP updates [W11]. Vulkan device contexts kept after unload degraded the compositor on hybrid GPUs (Handy #1775, closed). Crash when a dGPU was disabled under "Auto" [H2129] |
| Installer, signing, WebView2 | **NSIS per-user** (`-setup.exe`, no admin) + **MSI** for enterprise; sign with Azure Artifact Signing via `signtool` / `trusted-signing-cli` [W12][H27] | OV cert (HSM required since 2023); SignPath Foundation (OSS); Microsoft Store MSIX (free re-sign, no SmartScreen) [W12] | — | `tauri-bundler`; Handy's `signCommand` = `trusted-signing-cli` [H27] | Artifact Signing: ~$9.99/mo; individuals **US/Canada only** [W12][W20]. SmartScreen reputation builds per publisher over time and can reset on CA/identity change [W12][W19]. WebView2 ships in Win10 (Apr 2018+) and 11; use the default `downloadBootstrapper`; `offlineInstaller` adds ~127 MB [W13]. NSIS runs x86-emulated on ARM64 [W13]. Every bundled DLL must be signed, so a static ARM64 build avoids that [H-cargo]. WebView2 controller creation can fail with `0x80070578`, leaving a tray-only app [H2320] |

## 3. Notes by topic (only what the tables can't carry)

**macOS version matrix.**
- **14 Sonoma.** Floor for Core Audio taps (14.2/14.4), WhisperKit and MLX. Recommend **macOS 14 as the v2 minimum**. Below that, Meeting loopback needs SCK and full Screen Recording.
- **15 Sequoia.** Monthly Screen Recording re-prompts for SCK [M18]. Input Monitoring registration via `CGRequestListenEventAccess` is flaky [M1].
- **26 Tahoe.** Spotlight clipboard history honours transient markers [M12]. Same TCC model as 15.
- **27.0–27.2.** "Accessibility" was renamed "Device Control and Data Access" [M3].
- **27.3.** The SAPO / Accessibility split [M3][M4]. Developers report `AXIsProcessTrustedWithOptions(prompt)` returning false with no dialog and the old settings URLs doing nothing [M1]. The FDA deep-link URL changed [M9]. A new `kAXTrustedCheckOptionTargetBundleIdentifier` option checks access per target app (undocumented) [M4].

**macOS hotkey design.** Default binding: a modifier-only hold (e.g. Right-Option or Ctrl+Opt). A listen-only tap sees it, it survives Secure Input, and it doesn't need suppression. A keyed combo gets a Carbon `RegisterEventHotKey` shadow, as Handy does when secure input is sustained [H-si]. Never run a `defaultTap`: it needs PostEvent, risks a system-wide hang on revoke [M2], and buys only keystroke swallowing.

**Text injection strategy (both OSes).**
- Default is clipboard + paste chord with receipt-based restore [H-ptx].
- Per-app overrides: "type instead" for Citrix/RDP; "Ctrl+Shift+V" for terminals on Windows; "copy only".
- Never send the chord while the user's hotkey modifiers are still down [H2051].
- Log paste outcome as Pasted / Blocked (elevated or SAPO-denied) / Copied, and show it in the overlay.

**Meeting stereo layout.** macOS: one aggregate device {mic sub-device + tap} gives one IOProc and one clock. Map mic→L and tap→R **(unverified, test drift)**. Windows: two WASAPI clients (mic capture + loopback) on separate clocks. Align them with `IAudioCaptureClient::GetBuffer` QPC timestamps and zero-fill loopback gaps.

## 4. How Handy (cjpais/Handy v0.10.3, 2026-12-07; Tauri 2) handles each item

Source: `src-tauri` on main, fetched 2026-12-24 [H-cargo].

| Area | macOS | Windows |
|---|---|---|
| Hotkey | `handy-keys` (blocking CGEventTap, needs Accessibility). Falls back to `tauri-plugin-global-shortcut` (Carbon). `secure_input.rs` polls `IsSecureEventInputEnabled` and shadow-registers keyed bindings via Carbon [H-si]. Tap vs hold is classified by event time, not dequeue time (PR #2097) | `handy-keys` LL hook (blocking), with Tauri global-shortcut as an option |
| Text injection | `enigo` (HID tap) Cmd+V with a layout-aware V keycode [H-in]. "Reliable paste" lazy-promise transaction with Transient/Concealed markers [H-ptx]. Direct typing via `enigo.text` | `enigo` Ctrl+V / Ctrl+Shift+V / Shift+Insert. Delayed-render clipboard plus history/cloud exclusion formats [H-ptx]. Elevated foreground → reports `Blocked` [H16] |
| Overlay | `tauri-nspanel`: `nonactivating_panel`, `PanelLevel::Status`, `can_join_all_spaces + full_screen_auxiliary`, `can_become_key_window:false` [H-ov] | Webview window `focusable(false)`, `always_on_top`, `skip_taskbar`, transparent. Win32 `SetWindowPos(HWND_TOPMOST, SWP_NOACTIVATE)` on each show. Per-monitor physical-pixel placement and text-scale factor [H-ov] |
| Permissions | `tauri-plugin-macos-permissions` 2.4.0 (2026-12-21; check/request Accessibility, Input Monitoring, Mic, Screen Recording). Entitlements: mic + audio-input only. Reverted a "reset TCC before asking" change (PR #2552) | none needed |
| Audio | `handy-recorder` (cpal). **No system-audio capture**: a meeting-mode request (#1797) and a system-audio request (#248) are closed. VoiceFlow's Meeting Mode is a differentiator | same; RAW capture mode tested for #2141 |
| Acceleration | `transcribe-cpp` (ggml). Metal on arm64; **CPU-only on Intel** (#2340). Apple Intelligence SDK on the macos-26 runner | Vulkan + dynamic CPU backends on x64; **static CPU-only on ARM64** |
| Packaging | Separate `aarch64.dmg` / `x64.dmg`, hardened runtime, notarized in CI (`APPLE_*` secrets) [H27] | NSIS `-setup.exe` + MSI for x64 and arm64, signed with `trusted-signing-cli` (Azure) [H27]. Store listing requested (#1428, open) |

**Open Handy issues relevant here (snapshot 2026-12-24, 71 open total):**
- **macOS:**
  - #2727 / #2546: Accessibility "Allow" does nothing and the app isn't listed on 27.3. Fix PRs #2709 (make Accessibility optional) and #2747 (session-tap paste under SAPO Choose Apps) are open.
  - #1281: system-wide freeze when Accessibility is revoked.
  - #1758: tap swallows mouse buttons 4/5.
  - #2609: direct typing garbles in Citrix.
  - #2677: no auto-paste into one app.
  - #2651: clipboard image restored as TIFF.
  - #2472 / #646: AirPods silence and Handoff theft.
  - #998 / #642: mute-while-recording on USB interfaces, and mute delay.
  - #2132: Dock bouncing on 27.2.
  - #1669: Touch Bar flicker.
  - #2639: microphone permission can't be granted.
- **Windows:**
  - #1314: hook hijacks other apps' binds.
  - #2726: media keys not saved.
  - #2141: Realtek F32 silence.
  - #2678: AirPods HFP audio loss.
  - #2408: tray E_FAIL kills the hotkey.
  - #2320: WebView2 `0x80070578`, tray-only.
  - #2480: Start-menu launch loses settings.
  - #2401: models missing after MSI auto-update.
  - #2759: onboarding window clipped at 150%.
  - #2129: dGPU disabled under Auto.
  - #1428: Store listing.
- **Both:**
  - #2051: modifiers sent with Ctrl+V.
  - #502 (critical): pastes the old clipboard. This drove the receipt-based paste.

## 5. Permissions onboarding flows

### macOS (14 / 15 / 26 / 27.3)

Re-check every grant when the app becomes active, and poll once a second while a Settings pane is open.

1. **Microphone (required).** Check `AVCaptureDevice.authorizationStatus(for:.audio)`. If undetermined, call `requestAccess` and the system prompt appears. If denied, open `x-apple.systempreferences:com.apple.preference.security?Privacy_Microphone` [M9].
2. **Input Monitoring (required for the hotkey).** Check `CGPreflightListenEventAccess()`. If false, call `CGRequestListenEventAccess()` once; it may show no prompt on 15.x/27.3 [M1]. Then open `…?Privacy_ListenEvent`. The app must be relaunched before the tap works **(unverified on 26/27)**.
3. **Auto-paste (optional; skippable, with copy-only mode as the fallback).** Explain the feature first.
   - ≤27.2: `AXIsProcessTrustedWithOptions({prompt:true})`, then `…?Privacy_Accessibility`.
   - 27.3+: send the user to Privacy & Security > **System & App Protection Override** and recommend **Choose Apps** with "At Any Time" for the apps they dictate into. Show a per-app status using `kAXTrustedCheckOptionTargetBundleIdentifier` [M4]. If the grant can't be confirmed, stay in copy-only mode (Handy PR #2709).
   - Never reset TCC for the user (Handy reverted it, PR #2552).
4. **System audio (Meeting Mode only, asked on first meeting start).** Show an explainer, then start the tap; macOS prompts "System Audio Recording Only" [M15]. If the first 2 s are all zeros while output is playing, or the tap returns `kAudioDevicePermissionsError`, show "Enable VoiceFlow under Screen & System Audio Recording → System Audio Recording Only" and open `…?Privacy_ScreenCapture`. The `Privacy_AudioCapture` anchor is **unverified**.
5. **Revocation handling.** When the Input Monitoring check flips false, or the tap reports `kCGEventTapDisabledByUserInput`, destroy the tap immediately and show a banner [M2].
6. **Release hygiene.** Use the same Developer ID and bundle ID for every build, and never patch the bundle in place, or every grant resets [M25].

### Windows 10 22H2 / 11 (x64, ARM64)

1. **First run / SmartScreen.** Until reputation builds, the download page and docs show "More info → Run anyway" [W12]. Prefer the per-user NSIS install, so no UAC prompt.
2. **WebView2** (if a webview framework is used). The installer bootstrapper fetches it only if missing [W13]. On a `0x80070578`-style failure, fall back to a native tray-only state with a "repair" link [H2320].
3. **Microphone.** Open the stream. If it fails with access denied, or the global "Let desktop apps access your microphone" toggle is off, show a deep link to `ms-settings:privacy-microphone` [W-ms]. If the stream opens but is all zeros (Realtek/APO), suggest RAW mode or another endpoint and link `ms-settings:sound-defaultinputproperties` [W15].
4. **Hotkey.** No permission needed. Test-capture the chosen combo and warn if Windows reserves it (Win+letter) [W2]. Explain that admin windows can't see the hotkey or receive pastes, and that VoiceFlow will copy instead [W3][W4].
5. **Clipboard.** Tell the user that transcripts are excluded from Win+V history and cloud sync [W6]. Link `ms-settings:clipboard`.
6. **Meeting Mode.** No permission prompt for loopback. Let the user pick "all system audio" (endpoint loopback) or "one app" (process loopback, 2004+) [W7][W8].
7. **Acceleration.** Probe Vulkan devices. On Win11 24H2+, optionally let Windows ML fetch the NPU/GPU EP (it downloads, so ask). On Win10, stay on Vulkan/CPU [W11].

## 6. Open questions to settle with prototypes

- Does `CGRequestListenEventAccess` reliably list the app on 26.x and 27.3 for a signed, notarized build? Does the Input Monitoring grant require a relaunch?
- 27.3 SAPO: does a session-tap Cmd+V need anything beyond "Choose Apps"? Is the menu-bar transparency indicator shown on every paste [M3]? Can per-target status be read reliably?
- One aggregate device (mic + tap) vs two streams: measured drift over 60 min on macOS 14/15/26.
- Process loopback on Windows 10 22H2 (19045): does `EXCLUDE` mode work as on 11?
- Is a `uiAccess` per-machine variant worth shipping, given dictation into admin terminals?
- For individual-developer Windows signing: OV cert, SignPath (OSS), or the Store (MSIX) as the primary channel?

## Sources

**macOS / Apple**
- [M1] Apple Developer Forums 857997, "Reading Mouse Events with CGEvent tap… macOS 27.3", DTS (Quinn) answers, Nov–Dec 2026: https://developer.apple.com/forums/thread/857997
- [M2] Apple Developer Forums 844416, system input hang when Accessibility revoked with an active tap (FB24619068), Sep 2026: https://developer.apple.com/forums/thread/844416
- [M3] MacRumors, "macOS 27.3 Warns Against Giving AI Apps Full Mac Control", 2026-11-16: https://www.macrumors.com/2026/11/16/macos-27-3-full-desk-access/
- [M4] Recall.ai, "macOS 27.3: Breaking Changes to Accessibility APIs", 2026-12-13 (upd. 12-14): https://www.recall.ai/blog/ax-app-access
- [M5] St. Clair Software, "System & App Protection Override in macOS 27.3", 2026-12-14: https://www.stclairsoft.com/blog/2026/12/14/system-app-protection-override-in-macos-27-3/
- [M9] Deep-link anchors: Apple forum 761193 (accessed 2026-12-24) https://developer.apple.com/forums/thread/761193 ; Ventura list https://github.com/bvanpeski/SystemPreferences/blob/main/macos_preferencepanes-Ventura.md ; 27.3 FDA URL change https://developer.apple.com/forums/thread/858112
- [M10] 20-unit limit: Qt forum https://forum.qt.io/topic/46579 (2014); emoji/surrogates & DTS remark: https://developer.apple.com/forums/thread/706245 (2022)
- [M11] Electron accessibility docs, `AXManualAccessibility` (accessed 2026-12-24): https://www.electronjs.org/docs/latest/tutorial/accessibility ; Apple forum 756895: https://developer.apple.com/forums/thread/756895
- [M12] https://nspasteboard.org/ (accessed 2026-12-24); Tahoe clipboard history thread: https://developer.apple.com/forums/thread/794798 (2025)
- [M13] NSPanel overlay recipe tested on macOS 26: https://developer.apple.com/forums/thread/826308 (2026); WebKit fullscreen bug FB24577577: https://developer.apple.com/forums/thread/846037 (2026)
- [M15] AudioCap README (macOS 14.4 API, permission, no public check API), repo updated 2025-08-07: https://github.com/insidegui/AudioCap ; Apple sample "Capturing system audio with Core Audio taps": https://developer.apple.com/documentation/coreaudio/capturing-system-audio-with-core-audio-taps
- [M16] cpal CHANGELOG (0.17.0 2025-12-20 CoreAudio loopback macOS >14.6; 0.18.1 2026-06-07 tap fixes; Unreleased explicit loopback API): https://github.com/RustAudio/cpal/blob/master/CHANGELOG.md ; cpal PR #1441 (2026-11-30): https://github.com/RustAudio/cpal/pull/1441 ; headset-mic report: https://github.com/fullo/Sussurro/pull/206
- [M17] screencapturekit-rs README v12.0.2 (2026-12-10): https://github.com/doom-fish/screencapturekit-rs
- [M18] 9to5Mac, Sequoia monthly screen-recording prompt, 2024-08-14: https://9to5mac.com/2024/08/14/macos-sequoia-screen-recording-prompt-monthly/
- [M19] Apple forum 825780, tap delivers all-zero buffers (2026): https://developer.apple.com/forums/thread/825780
- [M20] whisper.cpp README (v1.9.6, 2026-11-23): Metal, Core ML/ANE, ANEForge, Vulkan, OpenVINO: https://github.com/ggml-org/whisper.cpp
- [M22] WhisperKit README v1.2.0 (2026-12-18), macOS 14+: https://github.com/argmaxinc/WhisperKit
- [M23] FluidAudio README v0.18.8 (2026-12-20), ANE/CoreML, Parakeet TDT v3: https://github.com/FluidInference/FluidAudio
- [M24] MLX install docs (Apple silicon, macOS ≥14/15, no x86_64), v0.33.0 2026-12-18: https://github.com/ml-explore/mlx/blob/main/docs/src/install.rst
- [M25] Apple forum 795739, permission loss with ad-hoc signature (2025): https://developer.apple.com/forums/thread/795739 ; identity change 785384: https://developer.apple.com/forums/thread/785384
- [M-fn] Fn/Globe flag vs HID usage: https://developer.apple.com/forums/thread/766200 ; TidBITS Fn key, 2023-11-16: https://tidbits.com/2023/11/16/the-hidden-secrets-of-the-fn-key/

**Windows / Microsoft**
- [W1] LowLevelKeyboardProc (updated 2025-07-16): https://learn.microsoft.com/en-us/windows/win32/winmsg/lowlevelkeyboardproc
- [W2] RegisterHotKey (updated 2025-07-01): https://learn.microsoft.com/en-us/windows/win32/api/winuser/nf-winuser-registerhotkey
- [W3] SendInput (updated 2025-07-01): https://learn.microsoft.com/en-us/windows/win32/api/winuser/nf-winuser-sendinput
- [W4] UAC: Only elevate UIAccess apps in secure locations (accessed 2026-12-24): https://learn.microsoft.com/en-us/windows/security/threat-protection/security-policy-settings/user-account-control-only-elevate-uiaccess-applications-that-are-installed-in-secure-locations ; Security considerations for assistive tech: https://learn.microsoft.com/windows/win32/winauto/uiauto-securityoverview
- [W5] AutoHotkey MenuMaskKey (vkE8) docs: https://www.autohotkey.com/docs/v1/lib/_MenuMaskKey.htm ; win-hotkeys hook source: https://docs.rs/win-hotkeys/0.5.1/src/win_hotkeys/hook.rs.html
- [W6] Clipboard Formats, Cloud Clipboard & history formats (updated 2025-04-15): https://learn.microsoft.com/en-us/windows/win32/dataxchg/clipboard-formats
- [W7] Loopback Recording (updated 2025-04-16): https://learn.microsoft.com/en-us/windows/win32/coreaudio/loopback-recording
- [W8] AUDIOCLIENT_PROCESS_LOOPBACK_PARAMS (updated 2024-02-22): https://learn.microsoft.com/en-us/windows/win32/api/audioclientactivationparams/ns-audioclientactivationparams-audioclient_process_loopback_params ; OBS Application Audio Capture (Win10 2004+): https://obsproject.com/kb/application-audio-capture-guide ; win-capture-audio: https://github.com/bozbez/win-capture-audio
- [W9] wasapi-rs README (0.28.0, 2026-11-28): https://github.com/HEnquist/wasapi-rs
- [W10] DirectML maintenance-mode note (updated 2025-11-20): https://learn.microsoft.com/en-us/windows/win32/direct3d12/dml-redirect
- [W11] Windows ML, select execution providers (updated 2026-07-15): https://learn.microsoft.com/en-us/windows/ai/new-windows-ml/select-execution-providers
- [W12] Code signing options for Windows app developers (updated 2026-11-10): https://learn.microsoft.com/en-us/windows/apps/package-and-deploy/code-signing-options
- [W13] Tauri v2 Windows installer docs (updated 2026-12-22): https://v2.tauri.app/distribute/windows-installer/
- [W14] Tom's Hardware, Windows 10 consumer ESU extended to 2027-10-12 (2026-06-26): https://tomshardware.com/software/windows/microsoft-extends-free-windows-10-security-updates-for-a-second-year
- [W15] Handy #2141, Realtek F32 digital silence (2026-09-24): https://github.com/cjpais/Handy/issues/2141
- [W17] Community NPU STT: OpenWhispr PR #3032 https://github.com/OpenWhispr/openwhispr/pull/3032 ; openwritr-windows https://github.com/trsdn/openwritr-windows (2026)
- [W18] Electron BrowserWindow API (accessed 2026-12-24): https://www.electronjs.org/docs/latest/api/browser-window
- [W19] SmartScreen reputation for developers: https://learn.microsoft.com/windows/apps/package-and-deploy/smartscreen-reputation ; Trusted Signing reputation regression Q&A (Apr 2026): https://learn.microsoft.com/en-us/answers/questions/5855708/trusted-signing-regression-in-smartscreen-reputati
- [W20] Azure Artifact Signing quickstart (accessed 2026-12-24): https://learn.microsoft.com/en-us/azure/artifact-signing/quickstart
- [W-ms] Launch Windows Settings, ms-settings URIs (updated 2026-11-02): https://learn.microsoft.com/en-us/windows/apps/develop/launch/launch-settings

**Handy (github.com/cjpais/Handy, main @ 2026-12-24; v0.10.3 released 2026-12-07)**
- [H-cargo] `src-tauri/Cargo.toml` (backend-per-arch comments, #2340): https://github.com/cjpais/Handy/blob/main/src-tauri/Cargo.toml
- [H-ptx] `src-tauri/src/paste_tx/{mod,macos,windows}.rs` (receipt-sequenced paste): https://github.com/cjpais/Handy/tree/main/src-tauri/src/paste_tx
- [H-si] `src-tauri/src/secure_input.rs`: https://github.com/cjpais/Handy/blob/main/src-tauri/src/secure_input.rs
- [H-in] `src-tauri/src/input.rs` (layout-aware Cmd+V): https://github.com/cjpais/Handy/blob/main/src-tauri/src/input.rs
- [H-ov] `src-tauri/src/overlay.rs`: https://github.com/cjpais/Handy/blob/main/src-tauri/src/overlay.rs
- [H-ent] `src-tauri/Entitlements.plist`, `Info.plist`, `tauri.conf.json`: https://github.com/cjpais/Handy/tree/main/src-tauri
- [H-hk] handy-keys README (macOS needs Accessibility; Windows LL hooks; blocking), 0.3.6 2026-12-04: https://github.com/handy-computer/handy-keys
- [H-fn] Handy PR #1926 (fn/Globe only on Apple keyboards), merged 2026-08-17: https://github.com/cjpais/Handy/pull/1926
- [H6] Handy PR #2747 (session tap vs HID tap under SAPO Choose Apps), open, Dec 2026: https://github.com/cjpais/Handy/pull/2747
- [H7] Handy issues #2546 (2026-11-23) and #2727 (2026-12-20): https://github.com/cjpais/Handy/issues/2546 , https://github.com/cjpais/Handy/issues/2727
- [H8] Handy PR #2709 (Accessibility optional), open, Dec 2026: https://github.com/cjpais/Handy/pull/2709
- [H16] `src-tauri/src/clipboard.rs` `paste()` elevated-window check: https://github.com/cjpais/Handy/blob/main/src-tauri/src/clipboard.rs
- [H27] `.github/workflows/release.yml` and `build.yml` (matrix, signing): https://github.com/cjpais/Handy/tree/main/.github/workflows
- [H<n>] Any other `H` + number is issue `https://github.com/cjpais/Handy/issues/<n>` (state as of 2026-12-24).
