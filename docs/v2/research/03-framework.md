# 03 - App framework / stack for VoiceFlow v2

Research worker 3 of 7. Date: 2026-12-24. Scope: which app framework v2 should be built with.

Labels used on every number: **[measured]** = I pulled it myself today (GitHub/crates.io/npm/pub.dev APIs or
local `pacman`), **[reported]** = a named source says so, **[guess]** = my estimate, no source.
Sizes from the GitHub API are bytes; "MB" below = 10^6 bytes unless marked MiB.
No package was installed; no framework was benchmarked locally, so all RAM and start-up numbers are reported or guessed.

---

## 1. TL;DR

- **Recommendation: Tauri 2 (2.13.x, stay off 3.0-alpha) + React/TS + a Rust core that reuses Handy's MIT crates**
  (`handy-keys` for hold-to-talk, `transcribe-cpp` for STT, `cpal` 0.18 for mic + loopback).
  This is the only stack where every hard requirement in the brief has already shipped in a 43.7k-star competitor:
  hold-to-talk with key release on Wayland, a layer-shell overlay on Hyprland/KDE/Sway, a non-activating NSPanel overlay
  on macOS, tray, signed auto-update, and in-process whisper/parakeet via ggml.
  The price is WebKitGTK on Linux. That means NVIDIA/DMABUF crashes, transparency ghosting on WebKitGTK 2.54,
  and about 600 MB summed idle RSS when hidden webviews are kept alive. All three have known fixes, listed in section 8.
- **Shortlist:**
  1. **Tauri 2**: lowest risk for a one-day agent-swarm build. Its weakness is Linux WebKitGTK.
  2. **Slint 1.19 (pure Rust, native)**: lightest, with no webview. It has no layer-shell or click-through, and agents know it less well.
  3. **Electron 45**: the most predictable rendering. It is heavy, has no key-release hotkeys and no layer-shell.
  4. **GPUI 0.3 (Zed)**: best motion and has a native layer-shell. It is pre-1.0 with no tray and little agent training data.
- **Drop:** Pyloid (repo idle since 2025-11-08 [measured]), Electrobun (forces `GDK_BACKEND=x11`, so it has no
  Wayland/layer-shell), Wails v3 (same WebKitGTK risk as Tauri with weaker native-audio/hotkey options), Flutter,
  iced, egui, Dioxus and Qt/cxx-qt (each lacks one load-bearing piece; see table).

---

## 2. How Handy is built (the bar to beat)

Repo `cjpais/Handy`: 43,722 stars, Rust, last push 2026-12-22, 212 open issues [measured, `gh api`, 2026-12-24].
Latest release v0.10.3 on 2026-12-07. The cadence is roughly every 1-3 weeks: 0.9.1 on 07-10, 0.10.0 on 11-02, 0.10.3 on 12-07 [measured].

**Stack.** Tauri 2 (`tauri = "2.11.5"`, features `tray-icon`, `macos-private-api`, `protocol-asset`), with React 18 + Vite 6 +
Tailwind 4 + zustand + zod in the webview, built with bun. IPC types are generated with `tauri-specta =2.0.0-rc.21`.
Source: [Handy Cargo.toml](https://github.com/cjpais/Handy/blob/main/src-tauri/Cargo.toml),
[package.json](https://github.com/cjpais/Handy/blob/main/package.json) [measured 2026-12-24].

| Concern | How Handy does it (file) |
|---|---|
| Hold-to-talk hotkey | Own crate `handy-keys` 0.3.x ([repo](https://github.com/handy-computer/handy-keys), MIT). macOS uses a CGEventTap and needs Accessibility. Windows uses a low-level keyboard hook. **Linux reads `/dev/input/event*` through evdev, so it works the same on Wayland, X11 and the console**, but the user must be in the `input` group; blocking a hotkey also needs `/dev/uinput`. `tauri-plugin-global-shortcut` is kept as an alternative backend (`shortcut/tauri_impl.rs`). |
| Paste | `clipboard.rs` writes the clipboard (wl-copy on Wayland), then sends the paste keystroke through a ladder of tools. On Wayland it tries `wtype` (skipped on KDE and GNOME, which lack virtual-keyboard), then `dotool`, then `ydotool`. On X11 it tries `xdotool`, then `ydotool`. Direct typing on KDE uses `kwtype`. The final fallback is `enigo` 0.6.1. macOS and Windows have their own `paste_tx/*.rs`. |
| Overlay, Linux | `overlay.rs`: a Tauri `WebviewWindow` with `transparent`, `decorations(false)`, `always_on_top`, `skip_taskbar`, `focusable(false)` and `focused(false)`, then **`gtk-layer-shell` 0.8**: `Layer::Overlay`, `KeyboardMode::None`, `exclusive_zone(0)`, edge anchor + margin. `HANDY_NO_GTK_LAYER_SHELL` lets the user opt out. |
| Overlay, macOS | `tauri-nspanel` (git, branch v2.1): `PanelLevel::Status`, `StyleMask::nonactivating_panel()`, `can_become_key_window:false`. |
| Overlay, Windows | Win32 `SetWindowPos(HWND_TOPMOST, SWP_NOACTIVATE)` re-applied on every show, because `set_always_on_top` "can be overridden". It also corrects for the Windows accessibility text-scale factor. |
| WebKit policy | `webkit_renderer.rs` sets `WEBKIT_DMABUF_RENDERER_FORCE_SHM=1` on WebKitGTK >= 2.54 and `WEBKIT_DISABLE_DMABUF_RENDERER=1` on older versions, before GTK init. A value the user has already set wins. ([file](https://github.com/cjpais/Handy/blob/main/src-tauri/src/webkit_renderer.rs)) |
| STT runtime | `transcribe-cpp` 0.6.0 ([repo](https://github.com/handy-computer/transcribe.cpp), MIT, 2.3k stars): ggml/GGUF covering Whisper (tiny through large-v3-turbo), Parakeet, Moonshine, Canary, Qwen3-ASR and others. The backend is chosen per target: Metal on Apple Silicon; CPU only on Intel Macs (Metal hang, #2340); Vulkan + dynamic CPU backends on Linux and Windows x64; static CPU on Windows ARM. **It runs in a supervised child process** (`engine_supervisor/`), so a GPU-driver crash or hang kills only the worker, which then restarts CPU-only. |
| Audio | Own crate `handy-recorder` 0.1.2 (cpal underneath); `rodio` for feedback sounds; `symphonia` + `rubato` for file decode and resampling; VAD with `earshot` and Silero. |
| Other | `rusqlite` (bundled) for history; `hf-hub` fork for cancellable downloads; plugins for updater, autostart, single-instance, store, fs, dialog, os, process, clipboard and log. Windows is signed with Azure Trusted Signing (`signCommand: trusted-signing-cli`). |

**Handy v0.10.3 bundle sizes** [measured, [release API](https://github.com/cjpais/Handy/releases/tag/v0.10.3)]:
- Windows: x64-setup.exe 17.2 MB, x64 msi 32.9 MB.
- macOS: aarch64 dmg 15.4 MB, x64 dmg 15.6 MB.
- Linux deb: amd64 34.9 MB.
- Linux rpm: x86_64 92.3 MB, because `tauri.conf.json` sets rpm compression to `none`.
- Linux AppImage: amd64 113.2 MB. It bundles WebKitGTK plus GStreamer (`bundleMediaFramework: true`) and the Vulkan transcribe libraries.

**Handy idle RAM on Linux** [reported, issue [#2610](https://github.com/cjpais/Handy/issues/2610), 2026-12-03, `pmap -x`, v0.10.2,
hidden in the tray with the overlay off]: 618 MB RSS in total.

| Process | RSS |
|---|---|
| handy | 178 MB |
| WebKitNetworkProcess | 50 MB |
| WebKitWebProcess (settings window) | 216 MB |
| WebKitWebProcess (overlay) | 174 MB |

The reporter's dirty-memory total was 135 MB, so much of the RSS is shared libraries. The issue is closed. Fix PRs
[#2717](https://github.com/cjpais/Handy/pull/2717) ("create the overlay webview only while the overlay is on") and
[#2718](https://github.com/cjpais/Handy/pull/2718) ("build the settings window only while it is open") were still open on 2026-12-24 [measured].
**Lesson: on Linux every hidden webview costs a whole WebKitWebProcess; create windows lazily and destroy them on close.**

**Handy's framework-related issues** [measured via `gh issue list`, 2026-12-24]:
- WebKit, closed but instructive:
  - [#2166](https://github.com/cjpais/Handy/issues/2166): the overlay flickers and turns into a white rectangle on WebKitGTK 2.54 with DMABUF disabled. Led to the FORCE_SHM policy.
  - [#2345](https://github.com/cjpais/Handy/issues/2345): segfault on Kubuntu 26.10 / KDE Wayland / AMD; only `WEBKIT_DISABLE_COMPOSITING_MODE=1` helped.
  - [#2024](https://github.com/cjpais/Handy/issues/2024): SIGSEGV inside JavaScriptCore's signal handler, with both system and bundled WebKit.
  - [#1660](https://github.com/cjpais/Handy/issues/1660) and [#1793](https://github.com/cjpais/Handy/issues/1793): JavaScriptCore's GC uses SIGUSR1, which collided with Handy's SIGUSR1 remote control. Result: phantom recordings and cut-off dictation.
  - [#1806](https://github.com/cjpais/Handy/issues/1806): the webview stuck at about 150 px layout width on Wayland.
  - [#1863](https://github.com/cjpais/Handy/issues/1863): the overlay never showed on multi-monitor KDE.
- Open:
  - [#2730](https://github.com/cjpais/Handy/issues/2730): on Linux, clicking the overlay kills dictation until restart.
  - [#1375](https://github.com/cjpais/Handy/issues/1375): on Wayland the overlay appears on the wrong monitor.
  - [#1742](https://github.com/cjpais/Handy/issues/1742): auto-paste fails on GNOME 50.1 (ext-data-control).
  - [#2601](https://github.com/cjpais/Handy/issues/2601): GNOME shows a RemoteDesktop prompt at every launch.
  - [#2723](https://github.com/cjpais/Handy/issues/2723): paste broken on Ubuntu 26.04 Wayland.
  - [#102](https://github.com/cjpais/Handy/issues/102): shortcut not working on Ubuntu 22.04 (45 comments).
  - [#844](https://github.com/cjpais/Handy/issues/844): Super can't be used as a modifier on Ubuntu.
  - [#2408](https://github.com/cjpais/Handy/issues/2408): tray update fails on Windows with E_FAIL, leaving the hotkey dead.
  - [#2320](https://github.com/cjpais/Handy/issues/2320): WebView2 controller creation fails on Windows, so the app runs tray-only.
- Takeaway: most of the open Linux pain is in **paste and input injection, which is the same for every framework**.
  The WebKit pain has mostly been fixed with environment variables and lifecycle changes.

---

## 3. Comparable shipped apps (installer size as an evidence base) [measured, GitHub release API, 2026-12-24]

| App (framework) | Latest | Win installer | macOS dmg | Linux |
|---|---|---|---|---|
| Handy (Tauri 2) | 0.10.3, 12-07 | 17.2 MB exe | 15.4 MB | deb 34.9 MB / AppImage 113.2 MB |
| Whispering / Epicenter (Tauri 2) | 7.11.0, 2025-12-27 | 12.7 MiB exe | 14.8 MiB | deb 17.1 MiB / AppImage 97.4 MiB |
| Vibe (Tauri 2, whisper) | 3.4.0, 12-01 | 42.9 MiB | 37.0 MiB | deb 34.4 MiB |
| OpenWhispr (Electron) | 1.12.7, 12-14 | 267.7 MiB | 356.6 MiB | deb 463.9 MiB / AppImage 536.6 MiB |
| Buzz (PySide6/Python) | 1.4.5, 08-23 | 4.1 MiB stub + 2.57 GiB of .bin | 447.5 MiB | wheel only |
| **VoiceFlow v1 (Pyloid)** | 1.6.2, 06-11 | 146.4 MiB | - | AppImage 868.2 MiB / tar.gz 925.6 MiB |
| LocalSend (Flutter) | 1.19.1, 12-12 | 19.0 MiB | 50.4 MiB | deb 23.5 MiB / AppImage 58.9 MiB |
| Halloy (iced) | 2026.10.1, 12-08 | 17.3 MiB | 43.0 MiB | tar.gz 24.6 MiB |
| Zed (GPUI, a full editor) | 1.33.0, 12-16 | 59.8 MiB | 91.6 MiB | tar.gz 94.7 MiB |

Cross-framework runtime benchmarks [reported, single-author blog tests, treat as rough]:

| Source | Tauri | Electron | Electrobun |
|---|---|---|---|
| [Better Stack](https://betterstack.com/community/guides/scaling-nodejs/tauri-vs-electron-vs-deno-vs-electrobun/), 2026: cold start | 311 ms | 273 ms | 773 ms |
| Better Stack, 2026: idle RAM | below Electron | - | 208 MB (it bundled Chromium) |
| [devsclub](https://devsclub.in/blog/tauri-vs-electron), 2026: installer | 57 MB | 323 MB | - |
| devsclub, 2026: idle RAM | 109 MB (main process alone about 36 MB) | 128 MB | - |

**Perspective [guess]:** a loaded Whisper/Parakeet model costs roughly 0.3-2 GB of RAM. The framework's 50-600 MB matters
most while idle and model-unloaded, which is the common state for a tray app. That favours Handy's unload-on-idle worker design whatever the framework.

---

## 4. Cross-cutting Linux facts that decide the overlay and hotkey

- **wlr-layer-shell** is implemented by wlroots (Sway, Hyprland, Wayfire), KWin (KDE) and Smithay (COSMIC). **It is not
  implemented in GNOME Mutter.** One low-authority source claims "experimental" support since Mutter 47; I found no
  Mutter release note confirming it [reported, [awob GNOME notes](https://jmylchreest.github.io/awob/getting-started/gnome),
  [KDE discuss](https://discuss.kde.org/t/how-do-i-write-a-dock-app-which-works-on-wayland/44641)].
  So on GNOME Wayland **no framework** gets a guaranteed always-on-top overlay. The workable fallbacks are an XWayland
  overlay window (`GDK_BACKEND=x11` for that process) or a GNOME Shell extension [guess; verify on GNOME 50].
- **Global hotkeys with key release on Wayland** can be done two ways:
  - **evdev**: works everywhere, but needs the `input` group. This is what `handy-keys` does.
  - **XDG GlobalShortcuts portal**: the spec defines `Activated` *and* `Deactivated` signals
    ([spec](https://flatpak.github.io/xdg-desktop-portal/docs/doc-org.freedesktop.portal.GlobalShortcuts.html)).
    Backends exist in KDE (5.27+), GNOME (48+) and xdg-desktop-portal-hyprland. There is **none for Sway/wlr or COSMIC**
    [reported via third-party projects, e.g. [starling #425](https://github.com/sims1253/starling/pull/425)].
    Rust has `ashpd` 0.14.3 with `receive_deactivated` [measured: code search in `client/src/desktop/global_shortcuts.rs`].
  - `global-hotkey` (used by tauri-plugin-global-shortcut) is **"Linux (X11 Only)"** per its
    [README](https://github.com/tauri-apps/global-hotkey). Its Wayland issue #28 has been open since 2022 [measured].
- **Tray**: StatusNotifierItem works on KDE, on Hyprland/Sway only with a bar that hosts SNI (waybar, quickshell), and on
  GNOME only with the AppIndicator extension (Ubuntu ships it; stock Fedora does not). This applies to every framework.
- **System audio**: `cpal` 0.18 now has native PipeWire and PulseAudio hosts and a `build_loopback_stream` API
  (WASAPI, plus a CoreAudio process-tap aggregate device). Its PipeWire and loopback fixes are still landing in Unreleased
  ([CHANGELOG](https://github.com/RustAudio/cpal/blob/master/CHANGELOG.md), [measured 2026-12-24]).
  On macOS, `screencapturekit` 12.0.2 is a fallback [measured, crates.io].
- The developer's own machine runs Hyprland with `webkit2gtk-4.1 2.54.1` and `gtk4-layer-shell 1.3.0` [measured, `pacman -Q`].
  The WebKitGTK 2.54 transparency gotcha (section 8) applies there on day one.

---

## 5. Comparison table

Legend: Y = first-party or proven in a shipped app; P = possible with your own native code or a third-party crate;
N = not available or blocked. Stars, latest version and last release are [measured] on 2026-12-24.

| | Tauri 2 | Electron | Electrobun | Wails v3 | Pyloid | Qt/QML (cxx-qt) | Flutter | Slint | GPUI | Dioxus | iced | egui |
|---|---|---|---|---|---|---|---|---|---|---|---|---|
| Latest stable (date) | 2.13.1 (12-13); 3.0-alpha.7 | 45.8.2 (12-18) | 2.0.8 (12-01), 2.0.9 betas daily | 3.2.0 (12-23); 3.0.0 on 10-26 | 0.27.1-beta (2025-10-07) | cxx-qt 0.10.0 (08-24) | 3.x, active | 1.19.1 (11-24) | 0.3.0 (12-09), pre-1.0 | 0.7.12 (12-10) | 0.14.0 (2025-12-07) | 0.38.1 (12-15) |
| GitHub stars | 114k | 125k | 13.2k | 37.4k | 0.5k | 1.6k (Qt itself is huge) | 182k | 25.1k | 8.7k (Zed 97.5k) | 40.3k | 32.4k | 33.0k |
| Installer size, typical | 12-43 MB win/mac, 17-35 MB deb, ~100 MB AppImage [measured, section 3] | 268-537 MB OpenWhispr [measured]; bare app ~80-100 MB [guess] | ~60 MB with Bun, ~175 MB with CEF on Linux [reported](https://github.com/blackboardsh/electrobun/issues/634) | 10-30 MB [reported, estimate](https://labhub.hopto.org/blog/culture/2026-05-14-desktop-app-frameworks-2026-tauri-electron-wails-compose-multiplatform-maui-flutter-comparison-deep-dive-2026?lang=en) | 146 MiB win / 868 MiB AppImage (v1) [measured] | 30-80 MB [guess] | 19-59 MiB (LocalSend) [measured] | ~10-25 MB [guess; Slint-cpp SDK 13.6 MB] | 60-95 MiB (Zed) [measured]; small app ~15-30 MB [guess] | like Tauri [guess] | 17-43 MiB (Halloy) [measured] | ~10-20 MB [guess] |
| Idle RAM | Linux 618 MB RSS with 2 hidden webviews [reported #2610]; ~110 MB [reported devsclub] | 128-300 MB [reported] | 64-208 MB [reported, conflicting] | ~WebKitGTK like Tauri [guess] | high (Qt WebEngine + Python) | 50-100 MB [guess] | 60-120 MB [guess] | 20-60 MB [guess] | 40-100 MB [guess] | like Tauri [guess] | 30-80 MB [guess] | 30-80 MB [guess] |
| Cold start | ~0.3 s [reported Better Stack] | ~0.27 s [reported] | ~0.77 s [reported] | ~Tauri [guess] | slow, seconds [v1 experience, guess] | <0.3 s [guess] | <0.5 s [guess] | <0.1 s [guess] | <0.2 s [guess] | ~Tauri | <0.2 s [guess] | <0.1 s [guess] |
| Linux rendering risk | **High-ish**: WebKitGTK NVIDIA/DMABUF ([tauri#9394](https://github.com/tauri-apps/tauri/issues/9394), [#14924](https://github.com/tauri-apps/tauri/issues/14924) transparent + NVIDIA = GBM error 71/ghosting), 2.54 damage ghosting, JSC segfaults; env-var fixes known | **Low**: bundled Chromium | **High**: forces X11 ([#568](https://github.com/blackboardsh/electrobun/issues/568)); CEF build still links WebKitGTK ([#634](https://github.com/blackboardsh/electrobun/issues/634)) | High: WebKitGTK 6.0 / GTK4 default, fresh code | High: Qt WebEngine software rendering (v1 pain) | Low-med: Qt RHI | Low-med: own GL/Vulkan | Low: winit + femtovg/skia/software | Low-med: own Vulkan/wgpu renderer | High: wry = WebKitGTK | Low-med: wgpu | Low-med: glow/wgpu |
| Overlay: transparent, top, no focus (Win / mac) | Y / Y (Handy: Win32 TOPMOST + `tauri-nspanel`) | Y / Y (`focusable:false`, `type:'panel'`) | P | Y / Y [reported, release notes] | Y | Y | P (window_manager) | P: transparency + always-on-top Y, no-focus needs raw handle | Y / P | P | P | Y (viewport flags) |
| Overlay on Wayland (layer-shell) | **Y** (`gtk-layer-shell` on the GTK3 window, shipped by Handy) | N (no hook into the Ozone surface) | N (X11 only) | P (would need gtk4-layer-shell via cgo on the native handle; unproven) | P (LayerShellQt) | Y (LayerShellQt, Qt 6) | N (plugin last published 2023-12) | N (winit) | **Y** (layer-shell window kind; zed PRs [#64994](https://github.com/zed-industries/zed/pull/64994), [#61420](https://github.com/zed-industries/zed/pull/61420)) | N | P (`iced_layershell` 0.19.1, third-party) | N |
| Click-through | Y (`set_ignore_cursor_events`) | Y (`setIgnoreMouseEvents`) | ? | ? | Y | Y | P | N (no input-region API) [guess] | P | P | P | Y (`mouse_passthrough`) |
| Tray (GNOME/KDE/Hyprland) | Y (libayatana; ksni in 3.0) | Y | Y (Ayatana) | Y | Y | Y (QSystemTrayIcon) | P (tray_manager 0.9.2) | **Y** (`SystemTrayIcon` since 1.17, 2026-06-24) | N (bring `tray-icon`/`ksni`) | P | N (bring a crate) | N (bring a crate) |
| Hold-to-talk with key **release** | Plugin: Pressed/Released, but **X11 only** on Linux. **Y via `handy-keys` (evdev) or `ashpd` portal** | N: `globalShortcut` is press-only; needs a native addon (uiohook is X11-only) | N | N: press-only callback; RegisterHotKey / X grab / portal ([docs](https://github.com/wailsapp/wails/blob/master/docs/mpress/content/features/keyboard/global-shortcuts.md)) | P (v1 used evdev/keyboard) | P (C++/Rust native) | P (hotkey_manager; Wayland unclear) | Y via `handy-keys` / `ashpd` | Y via `handy-keys` / `ashpd` | Y via crates | Y via crates | Y via crates |
| Auto-update + signing | **Y**: updater plugin 2.14.1 (minisign + latest.json), bundler does notarize, Windows `signCommand` | **Y**: electron-builder/updater, mature | Y: built-in bsdiff updater | Y: built-in updater with rollback | P | P (manual) | P (no first-party) | P: cargo-packager 0.11.8 (last 2025-11) / self_update | P (same) | P (dx bundle) | P | P |
| Native STT / audio in-process | **Y**: Rust - transcribe-cpp, whisper-rs 0.16, sherpa-rs, ort 2.0-rc.15, cpal 0.18 loopback | P: N-API (transcribe-cpp npm prebuilds, sherpa-onnx-node), audio through a native addon | P: Bun FFI | P: cgo (whisper.cpp Go bindings, malgo) | Y: Python (v1) | Y: C++/Rust | P: FFI (`sherpa_onnx` 2.0.4 pub) | **Y** (Rust) | **Y** (Rust) | Y (Rust) | Y (Rust) | Y (Rust) |
| Motion / polish | **Best tooling**: CSS + Motion 15, but compositing costs on WebKitGTK | Best (Chromium) | Web | Web | Web | Good (QML Behaviors/States) | Very good | Good (`animate`, states/transitions in DSL) | Good (`with_animation`, 120 fps) | Web | OK (`animation` since 0.14) | Weak (immediate mode) |
| Agent speed (training data, type feedback) | **High**: React/TS huge; Rust compiler catches errors. Pitfall: agents emit Tauri-1 APIs | Highest (JS everywhere) but weak types at the native edge | Low (beta, little data) | Medium (Go good; v3 new, data mostly v2) | Low | Medium-low (cxx-qt niche) | Medium-high | Medium-low (DSL, some data, LSP helps) | **Low** (pre-1.0 churn, little data) | Medium-low (0.6 → 0.7 churn) | Medium-low (yearly breaking releases) | High (stable, lots of examples) |
| Ecosystem / cadence, Dec 2026 | Very active; 2.x patch releases monthly; 3.0 adds CEF runtime ([migration guide](https://v3.tauri.app/start/migrate/from-tauri-2/)) | Very active, 8-week majors | Daily betas, small team | Active, weekly minors | **Stale >13 months** | Steady, small | Very active | Active, ~monthly | Active, driven by Zed's needs | Active | Slow releases, active repo | Active, ~6 weekly |

---

## 6. Shortlist (3 + 1)

### Option A - Tauri 2 (2.13) + React/TS + Rust core  -> RECOMMENDED

**For.** Handy is the proof that every hard requirement works on this stack in production today:
- hold-to-talk with release events on Wayland (`handy-keys`);
- a layer-shell overlay on Hyprland, KDE and Sway;
- an NSPanel overlay on macOS that does not steal focus;
- a Windows TOPMOST no-activate overlay;
- tray, minisign auto-update, Azure Trusted Signing and notarization;
- ggml STT in a crash-isolated worker.

Most of that is MIT-licensed crates v2 can depend on (`handy-keys`, `transcribe-cpp`) or patterns it can copy.
The dashboard is plain React/TS, where agents are fastest and motion is easiest (CSS transitions, Motion 15).
The Rust compiler gives agents hard feedback on the native side. `cpal` 0.18 covers mic plus loopback on all three OSes
for Meeting Mode. Installers land in the 15-35 MB class [measured, Handy], about 25-50x smaller than v1's 146 MiB exe and 868 MiB AppImage.

**Against.** WebKitGTK is the biggest risk on Linux:
- NVIDIA and transparent windows crash (GBM error 71) or ghost;
- WebKitGTK 2.54 drops transparent pixels unless the compositor is kept on SHM;
- JSC crashes occur, and JSC owns SIGUSR1;
- each live webview is a 170-220 MB RSS process [reported #2610];
- the AppImage is ~100 MB because it bundles WebKit and GStreamer.

Tauri 2 stays on GTK3 (webkit2gtk-4.1) while Wails has already moved to GTK4. `tauri-plugin-global-shortcut` is X11-only,
so hold-to-talk must come from `handy-keys` (input-group friction) or the portal (no Sway).
Linux paste is a tool ladder whatever the framework. Rust builds with ggml and Vulkan are slow on a cold CI [guess: 8-15 min].

**Risk for a ~1-day agent-swarm build: LOW-MEDIUM.** The unknowns are already solved in public code. The main risks
are CI build time and agents writing Tauri-1-style APIs (allowlist, `tauri::api::*`); a pinned skeleton and a
`cargo check` gate fix that.

### Option B - Slint 1.19 (all-native Rust, no webview)

**For.**
- No WebKit at all: no DMABUF or NVIDIA webview class of bugs, no helper processes. Idle RAM is likely 20-60 MB [guess] and the binary small.
- `SystemTrayIcon` has been built in since 1.17 and was hardened through 1.19 (Explorer restart, Flatpak permissions) [measured, CHANGELOG].
- The `.slint` DSL has declarative `animate` and states, which suits a minimal, tasteful UI.
- The same Rust core (handy-keys, transcribe-cpp, cpal) plugs in unchanged.
- Licence: GPLv3, royalty-free or commercial [reported, slint.dev]. The royalty-free licence fits a free desktop app with attribution.

**Against.**
- No layer-shell (winit) and no input-region or click-through, so on Hyprland, Sway and KDE the overlay falls back to
  compositor window rules, which is exactly the v1 hack. Fixing that means a second tiny overlay surface via
  `smithay-client-toolkit` 0.21 + tiny-skia, or `gtk4-layer-shell`. That is real work.
- No first-party updater or bundler: use `cargo-packager` (last release 2025-11-27) and hand-rolled signing.
- Agents know Slint far less well than React and make DSL syntax and property errors, though the compiler and LSP catch them.

**Risk for a ~1-day build: MEDIUM-HIGH**, driven by the overlay on Wayland and the packaging/updater gap.

### Option C - Electron 45

**For.**
- Bundled Chromium gives the most predictable rendering on every distro and GPU, and the best web motion.
- Biggest training corpus.
- Mature signing and update pipeline (electron-builder/updater).
- STT is reachable through `transcribe-cpp`'s npm prebuilt N-API package, and OpenWhispr (14k stars) ships this category of app on Electron.

**Against.**
- Size: 268-537 MiB installers for OpenWhispr [measured] and 128-300 MB idle [reported]. That fails "light" and is the opposite of beating Handy.
- No key-release in `globalShortcut`, so hold-to-talk needs a native addon (uiohook-napi is X11-only on Linux) or a Rust/C helper process.
- No layer-shell. On Wayland, always-on-top is ignored.
- Audio loopback needs native code anyway. At that point you have a Rust sidecar *and* Chromium.

**Risk for a ~1-day build: MEDIUM.** It is easy to build but fails the product goal (light, beat Handy on footprint).

### Option D - GPUI 0.3 (Zed's GPU UI) - the ambitious native route

**For.**
- GPU-rendered at up to 120 fps on Metal, DirectX 11 and Vulkan/wgpu [reported, README], with a Tailwind-like Rust styling API and `with_animation`.
- Has a Wayland **layer-shell window kind**, which Slint and egui lack.
- Transparent window backgrounds.
- Same Rust core as A and B. Powers Zed (97.5k stars) and Delta.

**Against.**
- Pre-1.0, with explicit breaking changes and no MSRV.
- `gpui` + `gpui_platform` crates only went public recently (0.3.0, 2026-12-09).
- No tray (bring `tray-icon` 0.29 / `ksni` 0.3.9 and bridge the event loops), no updater or bundler.
- Very little agent training data, so expect hallucinated APIs and slow loops.
- Layer-shell sizing and keyboard-interactivity PRs are still open ([#48466](https://github.com/zed-industries/zed/pull/48466), [#61420](https://github.com/zed-industries/zed/pull/61420)) [measured].

**Risk for a ~1-day build: HIGH.**

Not shortlisted:
- **Wails v3**: it has the same WebKitGTK exposure as Tauri, now on the newer GTK4/WebKitGTK 6 path. Its global shortcuts are press-only.
  It has no evdev or layer-shell story, and its native STT/audio would go through cgo. It is a good framework, but not better than Tauri for this app.
- **Electrobun**: X11-forced on Linux, beta.
- **Pyloid**: stale; it is the source of v1's pain.
- **Flutter**: layer-shell plugin dead since 2023; FFI for everything native.
- **iced**: one release per year, so agents mix 0.12/0.13/0.14 APIs.
- **egui**: immediate mode makes "tasteful motion" hard.
- **Dioxus desktop**: uses wry, so it gets Tauri's WebKit risk without Tauri's plugins.
- **Qt/cxx-qt**: strong technically (LayerShellQt, QML), but LGPL bundling, a heavy Qt runtime and a niche Rust binding slow agents down.

---

## 7. Recommendation and reasons

Pick **Tauri 2.13 + React 19 / TS + a Rust core**, with these four structural decisions that remove Handy's known pain up front:

1. **Hotkeys:** use `handy-keys` (evdev, key release everywhere) as the default backend. Add an `ashpd` GlobalShortcuts
   portal backend for users who will not join the `input` group (KDE, GNOME 48+, Hyprland). Never rely on
   `tauri-plugin-global-shortcut` on Linux.
2. **Overlay:** one small dedicated webview window. Use `gtk-layer-shell` on wlroots/KWin, `tauri-nspanel` on macOS
   and Win32 TOPMOST + NOACTIVATE on Windows. On GNOME Wayland, fall back to an XWayland window (test it).
   **Create it lazily and destroy it after the fade-out.** Draw the level meter on a `<canvas>`, keep transforms and opacity
   cheap, and throttle level events to 30 Hz (Handy uses 33 ms).
3. **STT in a supervised child process** (Handy's `engine_supervisor` pattern): GPU-driver crashes and hangs then cannot take
   down the UI, and unloading the model returns all of its memory.
4. **Dashboard window is created only when opened and destroyed on close**. This is Handy's open PRs #2717/#2718 done
   on day one, and it removes ~200 MB per hidden webview on Linux.

Why not wait for Tauri 3 or CEF: 3.0 is alpha.7 and its own guide says "keep production apps on 2.x" [reported, migration guide,
updated 2026-09-13]. CEF also adds ~100+ MB. Revisit only if WebKitGTK proves unshippable on target GPUs. CEF in 3.0 is the escape hatch that keeps the codebase.

Why not native-first (Slint/GPUI): they win on RAM and rendering safety. But the overlay on Wayland, the updater and agent
fluency are each a day-scale risk, and the one-day swarm cannot absorb three of them.

---

## 8. Top-pick skeleton

### Crates (`src-tauri/Cargo.toml`) - versions [measured, crates.io, 2026-12-24]

```toml
[build-dependencies]
tauri-build = { version = "2.8.1", features = [] }

[dependencies]
tauri = { version = "2.13.1", features = ["tray-icon", "image-png", "macos-private-api", "protocol-asset"] }
tauri-plugin-updater = "2.14.1"
tauri-plugin-single-instance = "2.5.5"     # also the CLI/IPC channel; do NOT use SIGUSR1
tauri-plugin-autostart = "2.7.0"
tauri-plugin-store = "2.5.1"
tauri-plugin-clipboard-manager = "2.5.0"
tauri-plugin-dialog = "2.9.0"
tauri-plugin-log = "2.10.2"
tauri-plugin-positioner = "2.4.0"          # tray-anchored dashboard placement (not the overlay)
tauri-specta = { version = "=2.0.0-rc.30", features = ["derive", "typescript"] }
specta = "=2.0.0-rc.29"                    # pin exactly; rc pairs must match (Handy pins rc.22/rc.21)
specta-typescript = "0.0.16"
handy-keys = "0.3.6"                       # MIT, hold-to-talk with release; evdev on Linux
transcribe-cpp = { version = "0.6.0", default-features = false, features = ["serde"] }  # per-target backends as in Handy
cpal = "0.18.2"                            # mic + loopback (WASAPI / CoreAudio tap / PipeWire)
rubato = "5.1.1"
hound = "3.5.1"
enigo = "0.6.1"                            # last-resort paste keystroke
arboard = "3.7.0"
rusqlite = { version = "0.44.0", features = ["bundled"] }
reqwest = { version = "0.13.5", features = ["json", "stream"] }   # model download + LLM calls
tokio = { version = "1.55.0", features = ["rt-multi-thread", "macros", "process", "sync", "time"] }
serde = { version = "1", features = ["derive"] }
serde_json = "1"
anyhow = "1"
log = "0.4"

[target.'cfg(target_os = "linux")'.dependencies]
gtk = "0.18"                               # must match what wry/tao link (GTK3)
gtk-layer-shell = { version = "0.8.2", features = ["v0_6"] }
webkit2gtk-sys = "2.0"                     # match wry's version, NOT latest 3.1.0; for the renderer policy
ashpd = "0.14.3"                           # GlobalShortcuts portal backend (Activated/Deactivated)

[target.'cfg(target_os = "macos")'.dependencies]
tauri-nspanel = "2.1.1"                    # now on crates.io (Handy still uses git branch v2.1)
transcribe-cpp = { version = "0.6.0", default-features = false, features = ["metal"] }  # aarch64 only; Intel = CPU

[target.'cfg(windows)'.dependencies]
windows = { version = "*", features = ["Win32_UI_WindowsAndMessaging", "Win32_Foundation"] }  # pin to the version in Cargo.lock from tauri; Handy uses 0.61.3

[profile.release]
lto = true
codegen-units = 1
strip = true
panic = "unwind"
```

Note: Handy pins `tao` to a fork for a Wayland CSD fix (tauri #11856) and a Windows shutdown veto. Its comment says the patch
"can go once we move to tauri 2.12". `tao` 0.38.0 shipped 2026-11-24 [measured], so on tauri 2.13 v2 should **not** need
the patch. Verify that hidden-then-shown windows on Wayland keep working titlebar buttons.

### Frontend (`package.json`) - versions [measured, npm, 2026-12-24]

- Runtime: `react@19.3.1`, `react-dom@19.3.1`, `react-router@8.5.5` (hash routes), `zustand@5.0.8`, `motion@15.0.3`, `tailwindcss@4.3.5`.
- Tauri: `@tauri-apps/api@2.13.0`, `@tauri-apps/plugin-updater@2.14.1`, `@tauri-apps/plugin-autostart@2.7.0`, `@tauri-apps/plugin-store@2.5.1`.
- Dev: `@tauri-apps/cli@2.13.1`, `vite@8.4.6`, `@vitejs/plugin-react@6.4.0`, `typescript@7.1.2`.

Keep the overlay a **separate Vite entry** (`overlay.html`) with no router or i18n, so its webview loads in milliseconds.

### Layout

```
voiceflow/
  package.json  vite.config.ts  tsconfig.json  index.html  overlay.html
  src/
    overlay/        Overlay.tsx, LevelMeter.tsx (canvas), overlay.css   # tiny bundle
    dashboard/      App.tsx, routes/{History,Settings,Models,Meetings,MeetingDetail}.tsx
    lib/bindings.ts                                                     # generated by tauri-specta
    lib/events.ts
  src-tauri/
    Cargo.toml  build.rs  tauri.conf.json  capabilities/{main.json,overlay.json}
    src/
      main.rs                    # calls linux_env::apply() BEFORE tauri::Builder
      lib.rs                     # builder, plugins, tray, lazy window factories
      linux_env.rs               # WebKit renderer policy (section 9)
      ptt/{mod.rs, keys_evdev.rs (handy-keys), keys_portal.rs (ashpd), state.rs}
      audio/{capture.rs, loopback.rs, resample.rs, wav.rs}
      stt/{supervisor.rs, worker.rs, protocol.rs, models.rs, download.rs}
      paste/{mod.rs, linux.rs, macos.rs, windows.rs}
      overlay/{mod.rs, linux_layer.rs, macos_panel.rs, windows_topmost.rs}
      meetings/{recorder.rs, transcribe.rs, llm.rs, summary.rs, export.rs, recovery.rs}
      db.rs  settings.rs  tray.rs
```

---

## 9. Known Linux gotchas for the top pick, with fixes

1. **WebKitGTK DMABUF crashes and blank windows (NVIDIA, some AMD; transparent windows worst).**
   Symptoms are GBM "Error 71", blank windows or ghosting ([tauri#9394](https://github.com/tauri-apps/tauri/issues/9394),
   [#14924](https://github.com/tauri-apps/tauri/issues/14924), [#14721](https://github.com/tauri-apps/tauri/issues/14721)).
   **Fix:** copy Handy's policy before GTK init:
   - WebKitGTK >= 2.54: set `WEBKIT_DMABUF_RENDERER_FORCE_SHM=1`. This keeps the compositor and avoids the transparent-pixel loss.
   - Older versions: set `WEBKIT_DISABLE_DMABUF_RENDERER=1`.
   - If the user already set either variable, leave it alone.
2. **Last-resort crash on KDE Wayland/AMD** ([Handy #2345](https://github.com/cjpais/Handy/issues/2345)): `WEBKIT_DISABLE_COMPOSITING_MODE=1`.
   Expose a "safe rendering" toggle in settings that relaunches with it, and document it. The same variable fixes blank
   windows under Xvfb in CI ([tauri#15936](https://github.com/tauri-apps/tauri/issues/15936)).
3. **SIGUSR1 belongs to JavaScriptCore's GC.** Using it for "toggle recording" caused phantom and truncated recordings
   ([#1660](https://github.com/cjpais/Handy/issues/1660), [#1793](https://github.com/cjpais/Handy/issues/1793)).
   **Fix:** CLI toggles go through `tauri-plugin-single-instance` argv forwarding or D-Bus. Never install handlers on SIGUSR1 or SIGUSR2.
4. **Hidden webviews cost about 200 MB each** ([#2610](https://github.com/cjpais/Handy/issues/2610)). **Fix:** create the
   dashboard and overlay windows lazily and `destroy()` them rather than hide. Set `app.windows: []` in tauri.conf.
5. **Layer-shell sizing.** Tauri's `set_size` calls `gtk_window_resize`, which layer surfaces ignore.
   **Fix:** `set_size_request(w,h)` then `resize(1,1)`, as in Handy's `configure_layer_shell_surface`.
   Set anchor and margin for position; you cannot use x/y on Wayland. Call `init_layer_shell()` **before** the window is
   first shown. Set `KeyboardMode::None` and `Layer::Overlay`.
6. **Overlay on the wrong monitor** ([#1375](https://github.com/cjpais/Handy/issues/1375), [#1863](https://github.com/cjpais/Handy/issues/1863)).
   **Fix:** call `gtk_layer_set_monitor` explicitly with the monitor under the cursor (or the focused output from compositor IPC).
   Do not leave it to the compositor default.
7. **Overlay steals input or breaks dictation when clicked** ([#2730](https://github.com/cjpais/Handy/issues/2730)).
   **Fix:** make the pill click-through by default (empty GDK input region / `set_ignore_cursor_events(true)`). Offer cancel through the hotkey or Esc, not a click.
8. **GNOME Wayland has no layer-shell.** **Fix:** detect GNOME and open the overlay as an XWayland window
   (`GDK_BACKEND=x11` scoped to that window is not possible, so the realistic path is a tiny overlay *process* or accepting
   a non-pinned window). Ship it as a known limitation for v2.0 [guess; needs a GNOME 50 test].
9. **Hotkeys:** evdev needs the `input` group (and `/dev/uinput` only if blocking the key). Onboarding must detect missing
   access, show the one-liner, and offer the portal backend instead. Sway/COSMIC have no portal backend, so the input group is required there.
10. **Paste:** framework-agnostic, but budget for it:
    - Ladder: on Wayland, wtype (not KDE or GNOME), then dotool, then ydotool; on X11, xdotool; on KDE, kwtype.
    - GNOME 50 needs ext-data-control ([#1742](https://github.com/cjpais/Handy/issues/1742)). Use `wl-copy` and avoid a RemoteDesktop-portal prompt loop ([#2601](https://github.com/cjpais/Handy/issues/2601)).
    - Use `wl-copy --sensitive` to keep dictations out of clipboard managers ([#2072](https://github.com/cjpais/Handy/issues/2072)).
    - Do not hard-code evdev keycode 29 for Ctrl ([#2004](https://github.com/cjpais/Handy/issues/2004)).
11. **Tray:** needs `libayatana-appindicator3` at runtime (deb/rpm depends). Note in onboarding that GNOME needs the
    AppIndicator extension and Hyprland needs an SNI-capable bar.
12. **Packaging size:**
    - The AppImage gets ~100 MB from bundled WebKit + GStreamer. Set `bundleMediaFramework: false` unless `<audio>` playback
      in the webview needs it. Meeting playback could instead stream through a Rust-side decoder or the `asset:` protocol;
      verify that WebKitGTK plays WAV without the bundled GStreamer plugins.
    - Keep rpm compression on; Handy's `none` doubles its size.
13. **Vulkan STT backend:** a ggml/Vulkan build needs `glslc`/Vulkan headers on Linux and Windows CI. Ship a CPU-only fallback
    worker (Handy restarts CPU-only after a GPU fault). Intel Macs must be CPU-only (Metal shader-compile hang, Handy #2340).

---

## 10. Unverified / open

- No local measurements of idle RAM or cold start for any framework; all numbers above are reported or guessed. A 30-minute
  spike measuring a hello-world Tauri 2.13 + overlay on this Hyprland box (summed PSS via `smem`) would settle it.
- GNOME 50 overlay behaviour (XWayland always-on-top under Mutter) is untested.
- Whether Mutter ships any layer-shell support in 49/50 is unconfirmed.
- Whether WebKitGTK `<audio>` plays local WAV without bundled GStreamer inside the AppImage is untested.
- Wails v3 native-handle access for gtk4-layer-shell was not researched beyond the docs.
- Electron's default Wayland/Ozone behaviour in v45 is not verified here.

## Sources (all accessed 2026-12-24)

- Handy: https://github.com/cjpais/Handy (Cargo.toml, package.json, tauri.conf.json, src-tauri/src/{overlay,clipboard,webkit_renderer}.rs,
  engine_supervisor/mod.rs, shortcut/handy_keys.rs); releases API; issues #102 #844 #1375 #1580 #1660 #1742 #1793 #1806 #1863 #2004 #2024
  #2072 #2166 #2320 #2345 #2408 #2601 #2610 #2723 #2730; PRs #2717 #2718
- handy-keys: https://github.com/handy-computer/handy-keys ; transcribe.cpp: https://github.com/handy-computer/transcribe.cpp
- Tauri 3 migration guide: https://v3.tauri.app/start/migrate/from-tauri-2/ ; global-shortcut plugin: https://v2.tauri.app/plugin/global-shortcut/
- global-hotkey README: https://github.com/tauri-apps/global-hotkey ; Tauri issues #9394 #14721 #14924 #15936
- Wails v3.0.0 release: https://github.com/wailsapp/wails/releases/tag/v3.0.0 ; global shortcuts doc (repo path above)
- Electrobun: https://github.com/blackboardsh/electrobun/issues/568 , /issues/634 ; https://github.com/blackboardsh/electrobun/blob/main/BUILD.md
- Electron globalShortcut: https://www.electronjs.org/docs/latest/api/global-shortcut ; https://github.com/electron/electron/issues/38288
- XDG GlobalShortcuts spec: https://flatpak.github.io/xdg-desktop-portal/docs/doc-org.freedesktop.portal.GlobalShortcuts.html
- ashpd: https://github.com/bilelmoussaoui/ashpd ; cpal CHANGELOG: https://github.com/RustAudio/cpal/blob/master/CHANGELOG.md
- Slint CHANGELOG: https://github.com/slint-ui/slint/blob/master/CHANGELOG.md ; GPUI: https://github.com/zed-industries/gpui
- Benchmarks: https://betterstack.com/community/guides/scaling-nodejs/tauri-vs-electron-vs-deno-vs-electrobun/ ;
  https://devsclub.in/blog/tauri-vs-electron ; https://labhub.hopto.org/blog/culture/2026-05-14-desktop-app-frameworks-2026-tauri-electron-wails-compose-multiplatform-maui-flutter-comparison-deep-dive-2026?lang=en
- GNOME layer-shell: https://jmylchreest.github.io/awob/getting-started/gnome ; https://discuss.kde.org/t/how-do-i-write-a-dock-app-which-works-on-wayland/44641
- Registry data: crates.io API, npm registry, pub.dev API, GitHub REST API (stars, releases, asset sizes)
