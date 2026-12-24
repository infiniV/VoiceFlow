# 04 — Linux desktop integration (VoiceFlow v2)

Research worker 4 of 7. Scope: hotkey (hold-to-talk), text injection, clipboard, overlay, audio, tray, autostart/single-instance, and sandboxing, across Linux desktops. Written 2026-12-24.
Citations are `[Rn]`, listed at the end with URL and date. "Verified here" means probed read-only on this machine: Omarchy/Arch, Hyprland 0.56.2 [R1].

## 0. Desktops and versions covered

| Column | Compositor / portal backend (version, date) |
|---|---|
| GNOME | Mutter/GNOME 50–51, xdg-desktop-portal-gnome (xdpg) 51.0 [R2][R37] |
| KDE | Plasma 6.7–6.8 (KWin 6.7 on wayland.app; bug fixes landing in 6.8.4) [R8][R37] |
| Hypr | Hyprland 0.57.2 (2026-11-09), xdph 1.5.0 (2026-10-28). This machine: 0.56.2 + xdph 1.4.1 [R1][R17][R33] |
| Sway | Sway 1.11, xdg-desktop-portal-wlr (xdpw) 0.9.0 (2026-11-12) [R11][R37] |
| niri | niri 26.04 (2026-04-25) plus `main` (unreleased "next release") [R12][R13] |
| COSMIC | cosmic-comp 1.11 (wayland.app), xdg-desktop-portal-cosmic epoch-1.12.0 [R15][R37] |
| X11 | i3 / XFCE on Xorg (native X11; no portals assumed) |

Legend: **Y** works · **P** partial or with caveats · **N** no · **cfg** user must add a config line · **dlg** one-time desktop consent dialog.

## 1. Capability matrix

### 1.1 Global hotkey with press AND release (hold-to-talk)

| Method | GNOME | KDE | Hypr | Sway | niri | COSMIC | X11 | Permission |
|---|---|---|---|---|---|---|---|---|
| XDG GlobalShortcuts portal | P (48+) | Y | P cfg | N | N (26.04); P on main | N | N | dlg (GNOME, KDE); config bind (Hypr) |
| `xx-hotkey-v1` Wayland protocol | N | N | Y (≥0.57) | N | Y on main | N | — | none; not exposed to sandboxed clients |
| Compositor bind → `voiceflow ptt start/stop` (CLI/IPC) | P toggle only | P toggle only | Y hold | Y hold | P (26.04 toggle; main hold) | P toggle (unverified) | i3 Y hold; XFCE toggle | user edits config / settings |
| evdev read (`/dev/input/event*`) | Y | Y | Y | Y | Y | Y | Y | `input` group or udev ACL (can read every keystroke) |
| X11 XGrabKey / XInput2 raw | XWayland-focused apps only | same | same | same | same | same | Y | none |

Details and evidence:
- **GNOME portal.** The backend shipped in xdpg 48.rc [R2]. On GNOME 50.x, field reports agree on three cases. A single non-modifier key (F9) gets `Activated` repeats every 30 ms after 500 ms, then one `Deactivated` [R3]. A chord (Ctrl+Space) gets repeated `Activated` and never `Deactivated` [R4]. A modifier-only shortcut (Alt_R) gets `Activated` only [R5]. In practice, hold-to-talk on GNOME works only for a single non-modifier key; other bindings need toggle mode or release inferred from the end of key repeats. The xdpg 51.rc notes say "Various fixes to the Global Shortcuts portal" [R2]. Whether that fixed chords is **unverified**. On GNOME 49, events never arrived for host apps with an empty app_id [R6]. xdg-desktop-portal ≥1.19 accepts a host app's ID only if `<id>.desktop` is installed, so register through `org.freedesktop.host.portal.Registry` before any other portal call [R7][R51].
- **KDE portal.** Sends both `Activated` and `Deactivated`. A bug where releasing an unrelated key also released a held shortcut was fixed in Plasma 6.8.4 (2026-11-23) [R8]. The `Activated`/`Deactivated` signals gained an activation token on 2026-12-14 [R9]. Modifier-only triggers through KGlobalAccel: **unverified**.
- **Hyprland portal.** xdph implements GlobalShortcuts (verified here, interface version 1) [R1]. The app cannot choose the key. The user runs `hyprctl globalshortcuts` and binds the shortcut with the `global` dispatcher. A press bind sends "activated" and a release bind sends "deactivated"; a boolean argument can force either [R10]. Modifier-only keysym binds (`Super_L + Alt_L`) are supported [R10].
- **Sway.** xdpw has no GlobalShortcuts. Its source has only `core`, `remotedesktop`, `screencast` and `screenshot` [R11].
- **niri.** On `main`, the portal works through xdg-desktop-portal-gnome plus gnome-control-center or DMS ≥2.2 (docs: "Since: next release") [R12]. Handy reported that shortcuts never fired on niri (#1870, closed 2026-08-07) [R14].
- **COSMIC.** No GlobalShortcuts. The feature request has been open since 2023-05-13. A 2026-12-13 report against xdpc 1.12.0 confirms it is still missing, and `cosmic.portal` does not list the interface [R15].
- **xx-hotkey-v1** went through wayland-protocols MR 525 and is marked experimental. It has `triggered` and `released` events and needs no dialog. A modifier-only trigger is accepted only as a *tap* that fires on release (no hold). Plain character keys are refused by the default policy [R16]. Hyprland merged it on 2026-10-26: "standalone modifier triggers (no press and hold support for these)" [R17]. niri merged it on 2026-12-18 [R18]. niri hides it from restricted (sandboxed) clients [R24]. This machine (0.56.2) has the predecessor `vicinae_hotkey_manager_v1`, not `xx_hotkey_manager_v1` [R1].
- **Compositor binds.** Hyprland: `bind` + `bindr` (hyprlang) or `{release=true}` (Lua config, 0.57) [R10][R25]. Sway/i3: `bindsym` + `bindsym --release` [R25]. niri `main`: `press {}` / `release {}` blocks, with release "guaranteed to run" and generic-modifier triggers like `Alt+Shift` [R13]. GNOME and KDE custom shortcuts run a command on press only, so they get toggle mode (Handy documents `--toggle-transcription` for both) [R26].
- **Modifier interference.** With a compositor bind on a modifier combo, keys typed while the user still holds Super become shortcuts (Super+h…). Voxtype installs a Hyprland submap or Sway mode that blocks modifiers during output [R25]. Any injector must wait until all physical modifiers are released.
- **evdev.** handy-keys reads `/dev/input/event*` and needs the `input` group [R19]. Handy says it is "not well tested enough on Linux to make it a default" (#844) [R20]. Verified here: `/dev/input/event0` is `root:input 0660` with no user ACL, and the user is not in `input`. So evdev is **unavailable on this machine without setup** [R1].
- **X11.** `global-hotkey` 0.11 is X11-only on Linux (x11rb) and needs a non-modifier key [R21]. Under XWayland, an X11 grab sees keys only while an X11 window has focus [R7].
- **Modifier-only Ctrl+Super hold** works only through evdev, native-X11 XInput2 raw events, or compositor binds on Hyprland, Sway, i3 and niri `main`. Neither GNOME nor any portal path supports it.

### 1.2 Text injection at the cursor

| Method | GNOME | KDE | Hypr | Sway | niri | COSMIC | X11 | Permission |
|---|---|---|---|---|---|---|---|---|
| RemoteDesktop portal + libei (`ConnectToEIS`), keyboard-only | Y | Y | N | N (pointer only) | N | Y | — | dlg once with `persist_mode=2` and restore token |
| `zwp_virtual_keyboard_v1` (wtype) | N | N | Y | Y | Y | P | — | none (hidden from sandboxed clients on niri) |
| uinput (ydotool / dotool / in-process) | P | Y | Y | Y | Y | Y | Y | write on `/dev/uinput` (udev rule) |
| XTest | prompts via portal under XWayland | P | P | P | P | P | Y | none on X11 |
| Clipboard + paste chord | needs one injector above for the chord | | | | | | | as injector |

- **GNOME.** EIS support and session restore have existed since xdpg 45.beta [R2]. 51.rc "Fix input-only Remote Desktop sessions" [R2] suggests keyboard-only sessions were fragile before 51. LiveTyper (GNOME 50.1) sends Ctrl+V over a keyboard-only session: "GNOME asks once, and a restore token remembers the permission" [R4]. Handy prompts on every launch (#2601) because enigo's libei backend is initialized eagerly [R27].
- **KDE.** The portal was moved to libei on 2026-10-15. Persistence was fixed on 2026-05-20, after bug 480235 still reproduced on 6.6.3. Input-only sessions without screencast support landed on 2026-11-26 (expected in the next Plasma) [R9][R32]. Since Plasma 6.3 an installer can pre-authorize: `flatpak permission-set kde-authorized remote-desktop <app_id> yes` (empty id = host apps, broad) [R31].
- **Hyprland.** xdph has no RemoteDesktop. Verified here that the interface is absent [R1]. An upstream PR adding it with EIS has been open since 2026-10-30 [R33].
- **Sway.** xdpw 0.9.0 has RemoteDesktop, but `NotifyKeyboardKeycode` returns `-ENOTSUP` ("not supported!"); only pointer is implemented [R11].
- **niri.** Its D-Bus services include Mutter ScreenCast and DisplayConfig but no Mutter RemoteDesktop [R24]. So xdpg cannot provide RemoteDesktop there (inferred from the source listing).
- **COSMIC.** xdpc implements RemoteDesktop with EI (`remote_desktop_ei.rs`) [R15].
- **Virtual keyboard.** Supported by Hyprland, Sway, niri, COSMIC, Wayfire and labwc; not by Mutter or KWin [R34]. KDE bug 497774 (wtype support) is still open [R35]. Verified here: `zwp_virtual_keyboard_manager_v1` v1 is advertised [R1]. wtype uploads its own keymap, and browsers have mis-typed characters after keymap reloads on Hyprland 0.52.1 [R36]. On COSMIC, one report says keycodes are read numerically [R36b].
- **uinput.** Keycodes depend on the layout. ydotool sends raw US keycodes [R25], and Handy hardcodes evdev Ctrl keycode 29, which breaks `ctrl:*` XKB options (#2004) [R53]. On GNOME 50.1, ydotool's Ctrl+V failed to auto-paste in some setups (#1742, #2723) [R28]. Verified here: `/dev/uinput` already carries a `uaccess` ACL for the user, from the `steam-devices` and `sunshine` udev rules (`TAG+="uaccess"`) [R1].
- **XTest under GNOME/XWayland.** Still triggers the RemoteDesktop prompt; XTest does not bypass the portal [R27].
- **Unicode.** libei keyboard events use the compositor's keymap, so the client must map characters to keycodes with xkbcommon and cannot type characters missing from the layout [R29]. libei 1.6 (May 2026) added `ei_text` with UTF-8 and keysym events. Compositors had not shipped it at the time of writing [R30]. Verified here: libei 1.6.0 is installed [R1]. **Conclusion:** clipboard + paste is the only layout-proof path for non-ASCII text today.
- **Terminals.** Ctrl+V does not paste in most terminals. Since 2026, Handy's Linux default is Shift+Insert with the text on both CLIPBOARD and PRIMARY, so GUI apps and terminals (kitty, Ghostty, Alacritty, GNOME Terminal) both paste, then both are restored [R26].
- **Clipboard restore race.** Restoring after a fixed delay pastes stale text under load (Handy #502, 94 comments) [R53]. Restore after the target has read the data (the source's `send` event) plus a timeout. Keep transient text out of clipboard history (#2072) [R53].

### 1.3 Clipboard

| Method | GNOME | KDE | Hypr | Sway | niri | COSMIC | X11 |
|---|---|---|---|---|---|---|---|
| `ext-data-control-v1` / `zwlr-data-control` (no focus needed) | N | Y | Y | Y | Y | Y | — |
| Plain `wl_data_device` (needs keyboard focus) | P (wl-copy pops a surface; can hang) | Y | Y | Y | Y | Y | — |
| Clipboard portal (inside a RemoteDesktop session) | Y | Y | N | N | N | ? | — |
| X11 selection (native or XWayland) | Y via XWayland, no focus needed | Y | Y | Y | Y | Y | Y |

- Data-control support per wayland.app: Mutter 51 no; KWin 6.7, Hyprland 0.57.2, Sway 1.11, niri 26.04, COSMIC 1.11 yes [R37]. Verified here: `ext_data_control_manager_v1` v1 and `zwlr_data_control_manager_v1` v2 are advertised [R1].
- **GNOME.** Without data-control, wl-clipboard "will briefly pop up a tiny transparent surface", and it can hang if that surface doesn't get focus [R38]. arboard falls back to the X11 clipboard (Handy log on GNOME 50.1) [R28]. An X11 client can set the clipboard through XWayland without focus [R4]. The Clipboard portal exists since xdpg 45 and returns errors instead of fake success since 50.0 [R2]. KDE turned on `clipboard_enabled` for RemoteDesktop on 2025-11-13 [R9].
- KWin 6.5.1 broke `wl-copy` from wl-clipboard-rs (bug 511511) [R39], so test per KWin release.

### 1.4 Overlay window (transparent, always on top, no focus)

| Method | GNOME | KDE | Hypr | Sway | niri | COSMIC | X11 |
|---|---|---|---|---|---|---|---|
| `zwlr_layer_shell_v1`, overlay layer, `keyboard_interactivity=none` | N | Y (v5) | Y (v5) | Y (v4) | Y (v5) | Y (v5) | — |
| XWayland/X11 override-redirect or `_NET_WM_STATE_ABOVE` | P (separate X11 helper) | P | P | P | P | P | Y |
| Plain xdg_toplevel | N (steals focus, cannot set position) | N | N | N | N | N | — |
| GNOME Shell extension | P (user installs it) | — | — | — | — | — | — |

- Layer-shell version per compositor is from wayland.app [R40]. Verified here: `zwlr_layer_shell_v1` v5 [R1]. `keyboard_interactivity=none` means "the compositor should never assign it the keyboard focus". For a NULL output, "Generally this will be the one that the user most recently interacted with" [R40]. Passing NULL is the portable way to show the overlay on the active monitor. Handy places a fixed output and shows up on the wrong monitor (#1375) [R43].
- niri hides layer-shell from restricted clients [R24], so a Flatpak build on niri gets no overlay.
- **GNOME.** No layer-shell [R40]. Other projects run the overlay as an X11 window under XWayland with `_NET_WM_STATE_ABOVE` or override-redirect [R41]. Handy disables its overlay on Linux by default because "certain compositors treat it as the active window", which breaks pasting [R26][R55]. An optional GNOME Shell extension PR has been open since 2026-05-13 [R42].
- Bindings: gtk-layer-shell (GTK3) 0.8.2, 2024-12-09, used by Handy [R54][R56]; gtk4-layer-shell 0.9.0, 2026-11-21; smithay-client-toolkit 0.21.1 layer-shell, 2026-07-23 [R56]. Electron: no layer-shell support turned up in a 2026-12-24 search.

### 1.5 Audio (mic + system loopback)

| Item | All Wayland desktops + X11 (mainstream 2026 distros) |
|---|---|
| Sound server | PipeWire with pipewire-pulse. Verified here: "PulseAudio (on PipeWire 1.6.9)", default spec `float32le 2ch 48000Hz`, WirePlumber 0.5.18 [R1] |
| cpal | 0.18.0 (2026-06-06) adds native **PipeWire** and **PulseAudio** hosts (opt-in features `pipewire`, `pulseaudio`), default priority PipeWire > PulseAudio > ALSA, prefers 48 kHz. 0.18.2 (2026-08-16) fixes PipeWire. Unreleased: `build_loopback_stream()`; `build_input_stream` "no longer transparently open[s] loopback" [R44] |
| System audio | Pulse API: capture `<sink>.monitor`; verified here, every sink has a `.monitor` source [R1]. PipeWire: set `stream.capture.sink=true`, or target the sink by id, so WirePlumber links the sink's monitor [R57] |
| Hotplug | PipeWire registry global add/remove. cpal PipeWire now reports `DeviceNotAvailable` when a device is removed (unreleased) [R44] |
| Sample rate | Capture at native 48 kHz float, resample to 16 kHz mono in-app. Do not request 16 kHz from the server |
| Known failures | ALSA-host capture stalls after an overrun (Handy #2113). Bluetooth A2DP→HFP switch on open records silence (#2387). A leaked playback stream per chime wedges the PipeWire graph (#1973) [R45] |

### 1.6 Tray (StatusNotifierItem)

| GNOME | KDE | Hypr | Sway | niri | COSMIC | XFCE | i3 |
|---|---|---|---|---|---|---|---|
| P: needs the AppIndicator extension (on by default in Ubuntu, not in Fedora) [R46] | Y | P: depends on the bar. Verified here: quickshell owns `org.kde.StatusNotifierWatcher`, host registered [R1] | Y swaybar tray [R47] | P: depends on the bar (waybar, DMS) | Y `cosmic-applet-status-area` [R47] | Y, SNI in the panel systray since 4.15 [R48] | N: XEmbed only, needs snixembed [R48] |

Electron and GDBusProxy-based hosts had tray regressions in 2026 [R46]. Handy logs GNOME Shell pixbuf errors when it switches icons (#1784) [R49].

### 1.7 Autostart and single instance

| | GNOME | KDE | Hypr | Sway | niri | COSMIC | XFCE / i3 |
|---|---|---|---|---|---|---|---|
| `~/.config/autostart/*.desktop` | Y | Y | Y under uwsm (verified here: `xdg-desktop-autostart.target` active); else needs an `exec-once` line [R1][R50] | P: only with uwsm or a distro drop-in; else needs an `exec` line [R50] | Y with `niri-session` (`Wants=xdg-desktop-autostart.target`) [R50] | Y cosmic-session [R50] | XFCE Y; i3 needs an `exec` line |
| Background portal (Flatpak autostart) | Y | Y | N (verified here: no Background interface) [R1] | N | via xdpg | ? | — |

**Single instance and IPC.** Own a session-bus name and a socket at `$XDG_RUNTIME_DIR/voiceflow/ctl.sock`. A second launch forwards its arguments; `voiceflow ptt start|stop|toggle` is a tiny client that must not start GTK or WebKit, because that latency counts toward push-to-talk. Do not use SIGUSR1: WebKitGTK uses it internally, and Handy saw phantom recordings (#1660) [R26].

### 1.8 Flatpak / Snap consequences

| Capability | Flatpak | Snap (strict) |
|---|---|---|
| GlobalShortcuts / RemoteDesktop / Clipboard portals | Y (stable app id for free) | Y |
| xx-hotkey, virtual-keyboard, data-control, layer-shell | **N on niri**: filtered for restricted clients [R24]. Other compositors: unverified (Hyprland advertises `wp_security_context_manager_v1` [R1]) | not filtered by snapd (unverified) |
| evdev | `--device=input` (Flatpak ≥1.15.6; Flathub builders once rejected it) [R22] | `raw-input`: super-privileged, no auto-connect [R23] |
| uinput | `--device=all` only [R22] | `uinput`: super-privileged, no auto-connect [R23] |
| Spawning host wtype/ydotool | only via `flatpak-spawn --host` (a sandbox escape) | N |
| Audio | `--socket=pulseaudio` (monitors included) | `audio-record` + `pulseaudio` |
| Tray | `--talk-name=org.kde.StatusNotifierWatcher` | `desktop` |
| Autostart | Background portal (absent on Hyprland here) | XDG autostart |
| Compositor-bind CLI | `flatpak run --command=voiceflow … ptt start` is slow; use a D-Bus call instead | `snap run` is slow too |

Verdict: Flatpak works on GNOME and KDE, where everything goes through portals, and is degraded on wlroots-family compositors and niri. Ship native packages (deb, rpm, AUR, AppImage) first, with Flatpak second. Do not ship a Snap.

## 2. Recommended layered strategy

### 2.1 Startup capability probe (no prompts, under 50 ms, results cached)

| Step | Probe | How (Rust) |
|---|---|---|
| 1 | Session: `XDG_SESSION_TYPE`, `WAYLAND_DISPLAY`, `DISPLAY`, `XDG_CURRENT_DESKTOP`, `/.flatpak-info`, `$SNAP` | std |
| 2 | Wayland globals snapshot: `zwlr_layer_shell_v1`, `ext_data_control_manager_v1`, `zwlr_data_control_manager_v1`, `zwp_virtual_keyboard_manager_v1`, `xx_hotkey_manager_v1`, `zwp_primary_selection_device_manager_v1`, `zwlr_foreign_toplevel_manager_v1` | `wayland-client` registry roundtrip |
| 3 | Portal interfaces and versions: GlobalShortcuts, RemoteDesktop (+ `AvailableDeviceTypes` & 1 = keyboard), Clipboard, Background, `host.portal.Registry` | `zbus` introspect, or `ashpd` |
| 4 | Tray: `org.kde.StatusNotifierWatcher` owner + `IsStatusNotifierHostRegistered` | `zbus` |
| 5 | Devices: `access("/dev/uinput", W_OK)`; any readable `/dev/input/event*` with `EV_KEY` | `nix` / `evdev` |
| 6 | Audio: PipeWire socket present; Pulse `server_info` | `cpal` hosts |
| 7 | Stored state: RemoteDesktop restore token; GlobalShortcuts `ListShortcuts` (no dialog) | `ashpd` |

This exact probe sequence ran on this machine through busctl, WAYLAND_DEBUG and pactl [R1]. It is cheap and needs no privileges.

### 2.2 Method selection per capability (first available wins)

**Hotkey (hold-to-talk).** Default trigger on Linux is a single non-modifier key (Right Ctrl is a modifier, so prefer Pause, ScrollLock, Insert, F13–F24, or Super+key). Offer Ctrl+Super only where a method below supports it.
1. `xx-hotkey-v1` if advertised (Hyprland ≥0.57, niri next). No dialog; real press/release. Modifier-only triggers act as tap → toggle.
2. GlobalShortcuts portal. KDE: full hold. GNOME: hold for a single key; for chords or modifier-only, toggle with release inferred from the end of key repeats [R3][R4][R5]. Hyprland: register, then show the user the `global` bind lines to paste.
3. evdev, only if readable and the user opted in during setup. Works on every desktop, including modifier-only.
4. Native X11: XInput2 raw key events (passive, modifier-only OK), else XGrabKey (`global-hotkey`).
5. Compositor bind to `voiceflow ptt start/stop`. The app generates the exact snippet: Hyprland `bind`/`bindr` plus a modifier-blocking submap, Sway `bindsym --release`, niri `press{}`/`release{}`. GNOME, KDE, COSMIC and XFCE get toggle mode with step-by-step settings instructions.

**Injection.** Default output mode is "paste" (Unicode-safe); "type" is opt-in.
1. RemoteDesktop + libei, keyboard-only, `persist_mode=2`. Save the *new* restore token from every `Start` [R29]. Open the session lazily on first paste, never at launch (avoids Handy #2601). Targets: GNOME, KDE, COSMIC.
2. `zwp_virtual_keyboard_v1` in-process with a minimal keymap that holds only the paste chord. Targets: Hyprland, Sway, niri, labwc, Wayfire.
3. In-process uinput, if `/dev/uinput` is writable. Map keys through the live XKB keymap instead of hardcoding keycodes (Handy #2004). No ydotoold daemon.
4. XTest on native X11.

Before sending anything, wait until the hotkey method reports all modifiers released, with a 150 ms grace [R25]. Paste chord: Shift+Insert with CLIPBOARD and PRIMARY both set (covers terminals) [R26]. Allow a per-app override to Ctrl+V or Ctrl+Shift+V using the focused app_id from wlr-foreign-toplevel (Hyprland, Sway, niri, COSMIC) or X11 `WM_CLASS`.

**Clipboard.** Writes go through data-control if present. On GNOME, use the Clipboard portal on the same RemoteDesktop session (no extra consent), else an X11 selection through XWayland. Restore the previous contents after the target reads the data (`send` / `SelectionRequest`), capped at 1.5 s, and mark the transient copy as sensitive.

**Overlay.**
1. Layer-shell on the overlay layer: `keyboard_interactivity=none`, NULL output (the active monitor), empty input region (click-through), ARGB.
2. GNOME and other no-layer-shell sessions: a small separate overlay process on XWayland, override-redirect, with no input and placed on the primary monitor.
3. Native X11: override-redirect + `_NET_WM_WINDOW_TYPE_NOTIFICATION`.
4. None: tray state plus a sound cue. Never fall back to a focusable toplevel.

**Audio.** cpal 0.18 with the `pipewire` feature, then `pulseaudio`, then ALSA. For loopback, use pipewire-rs with `stream.capture.sink=true` on the default sink (or the Pulse `.monitor` source) until cpal releases its loopback API. Watch the registry for hotplug. Keep each mic stream open for the whole session to avoid Bluetooth HFP renegotiation per press. Reuse one feedback-sound stream.

**Tray.** Use SNI if a watcher with a registered host exists. Otherwise run without a tray: the launcher entry re-activates the window through single-instance. On GNOME, link the AppIndicator extension.

**Autostart.** Write an XDG autostart entry. For Sway, i3 and Hyprland without uwsm, show the `exec` line. In Flatpak, use `RequestBackground(autostart=true)`.

### 2.3 Minimal one-time setup (installer or first-run, each item explicit opt-in)

| Step | Needed on | Privilege | What it does |
|---|---|---|---|
| A. Install `<app-id>.desktop` (always) | all | none | Gives a stable app id for portals (xdg-desktop-portal ≥1.19 [R7]), autostart and launcher |
| B. Consent dialogs (GlobalShortcuts, RemoteDesktop) | GNOME, KDE, COSMIC | user click, once | Restore token persisted. On KDE the installer may pre-authorize with `kde-authorized` (Plasma ≥6.3) [R31] |
| C. Paste compositor snippet | Hyprland (without xx-hotkey), Sway, i3, niri | user edits config | App shows the snippet and a "copy" button; never edits compositor config silently |
| D. uinput udev rule `KERNEL=="uinput", SUBSYSTEM=="misc", TAG+="uaccess", OPTIONS+="static_node=uinput"` | only if A–C give no injector (e.g. Flatpak on a wlroots-family compositor) | root (pkexec), once | Lets the active-seat user write uinput with no group change. Same rule as steam-devices [R1] |
| E. evdev read access (`input` group or uaccess rule on keyboards) | only for modifier-only hold where nothing else works | root, plus logout | Any user process can read every keystroke. Off by default; warn clearly [R19][R25] |

On the six Wayland desktops, native packages need **no root setup** for core paste-on-hotkey: GNOME, KDE and COSMIC use portals; Hyprland, Sway and niri use virtual-keyboard plus a bind. The remaining gaps are hold-to-talk on GNOME chords, COSMIC (no portal) and niri 26.04. Steps D and E are fallbacks.

### 2.4 Telling the user what is missing

- A **System check** page plus `voiceflow doctor --json`. One row per capability: chosen method, state (OK / degraded / missing), why, and one concrete fix (button, snippet or link). Show only options valid for the session; Handy offers wtype on KDE and GNOME, where it cannot work (#2006) [R53]. Starling ships a comparable pure `evaluate(facts)` check [R7].
- Degraded states are named in plain words: "Hold-to-talk unavailable on GNOME with Ctrl+Space; using tap to start/stop (use a single key like F9 for hold)."
- Re-probe on portal owner change (NameOwnerChanged) and on `ShortcutsChanged` / session `Closed` [R7].

## 3. Libraries

| Crate / lib | Latest (date) | Maturity / notes | Use |
|---|---|---|---|
| ashpd | 0.14.3 (2026-11-21) | Mature, 26.8M downloads. GlobalShortcuts, RemoteDesktop (`persist_mode`, `ConnectToEIS`), Clipboard, InputCapture, Background, `register_host_app` [R56][R58] | portals |
| reis | 0.7.1 (2026-07-30) | Pure-Rust libei; used by enigo `libei` and LocalFlow [R29][R56] | EIS keyboard |
| zbus | 6.8.0 (2026-12-19) | Mature [R56] | D-Bus, single-instance |
| wayland-client / wayland-protocols(-wlr) | 0.31.15 (2026-07-22) / 0.32.13 / 0.3.12 | Mature (Smithay). xx-hotkey needs scanner-generated bindings from the XML [R56] | probe, virtual-kbd, data-control, xx-hotkey |
| smithay-client-toolkit | 0.21.1 (2026-07-23) | Mature; layer-shell, data-device, seat [R56] | native overlay |
| gtk-layer-shell (GTK3) | 0.8.2 (2024-12-09) | Stale, GTK3 stack; Handy uses it [R54][R56] | Tauri overlay |
| gtk4-layer-shell | 0.9.0 (2026-11-21); C lib 1.3.0 here | Active [R1][R56] | GTK4 overlay |
| evdev | 0.13.2 (2025-09-15) | Mature; read and uinput (`VirtualDevice`) [R56] | evdev hotkey, uinput |
| handy-keys | 0.3.6 (2026-12-04) | Young; evdev on Linux, modifier-only support [R19][R56] | reference |
| enigo | 0.6.1 (2025-08-28) | Features `x11rb` (default), `wayland`, `libei`; eager libei triggers prompts [R27][R56] | avoid as primary on Linux |
| rdev | 0.5.3 (2023-06-26) | Stale upstream; Handy uses the rustdesk fork [R54][R56] | avoid |
| global-hotkey | 0.11.0 (2026-12-03) | X11 only on Linux; Pressed/Released states [R21][R56] | X11 path |
| x11rb | 0.14.0 (2026-07-16) | Mature; XInput2, XTest [R56] | X11 |
| arboard | 3.7.0 (2026-10-15) | Mature; data-control, X11 fallback [R28][R56] | clipboard |
| wl-clipboard-rs | 0.9.5 (2026-10-26) | Data-control only; KWin 6.5.1 regression [R39][R56] | clipboard (non-GNOME) |
| cpal | 0.18.2 (2026-08-16) | Mature; native PipeWire/Pulse hosts since 0.18 [R44] | audio |
| pipewire (pipewire-rs) | 0.10.1 (2026-08-19) | Official freedesktop bindings [R56] | loopback, hotplug |
| libpulse-binding | 2.30.1 (2025-04-19) | Mature, slow cadence [R56] | Pulse fallback |
| ksni | 0.3.9 (2026-12-11) | Pure Rust SNI, no GTK [R56] | tray (non-Tauri) |
| tray-icon | 0.29.0 (2026-12-23) | Tauri's tray crate (Linux backend not verified here) [R56] | tray (Tauri) |
| tauri-plugin-global-shortcut / -single-instance / -autostart | 2.4.1 / 2.5.5 / 2.7.0 (Oct 2026) | Shortcut plugin = global-hotkey (X11 only) [R21][R56] | Tauri glue |
| Non-Rust | libportal 0.11 (C), libei 1.6.0 (C), layer-shell-qt (Qt), Electron `GlobalShortcutsPortal` (press callback only, needs portal identity) [R1][R52] | | |

## 4. How Handy handles Linux (v0.10.3, 2026-12-07; 43.7k stars)

| Area | Handy's approach | Evidence |
|---|---|---|
| Hotkey | Default `tauri-plugin-global-shortcut` (X11 / XWayland only). Experimental `handy-keys` (evdev + `input` group). CLI `--toggle-transcription` and SIGUSR2 for compositor binds (toggle only). Portal backend PR #1287 still open | [R26][R54][R59] |
| Injection | New installs paste with Shift+Insert (clipboard + primary, then restore). "Direct" typing through wtype, dotool, ydotool or xdotool; enigo fallback (libei → GNOME prompt). Ubuntu 26.04 guide: ydotool + `input` group + handy-keys | [R26][R55] |
| Clipboard | wl-copy if installed, else arboard (X11 fallback on GNOME) | [R28][R55] |
| Overlay | gtk-layer-shell, **off by default on Linux** (focus stealing); separate GNOME-extension PR open | [R26][R42] |
| Tray / autostart / single instance | tauri tray-icon, tauri-plugin-autostart, tauri-plugin-single-instance | [R54] |
| Packaging | deb, rpm (unsigned, #2622), AppImage (stale process after update, #2560). Flatpak PR #548 open since 2026-01-07 | [R59] |

Open Linux/Wayland issues (as of 2026-12-24) [R59]:

| # | Opened | Title (short) |
|---|---|---|
| 1742 | 2026-07-21 | Auto-paste fails on GNOME 50.1: no ext-data-control |
| 2723 | 2026-12-19 | Auto-paste not working on Ubuntu 26.04 Wayland (ydotool active) |
| 2601 | 2026-12-02 | GNOME: RemoteDesktop prompt at every launch |
| 2006 | 2026-08-30 | Typing-tool list offers wtype on KDE/GNOME |
| 2004 | 2026-08-30 | Paste hardcodes evdev keycode 29 for Ctrl |
| 2072 | 2026-09-12 | Keep temporary pastes out of clipboard history |
| 1375 | 2026-05-10 | Overlay on wrong monitor (Kubuntu) |
| 2730 | 2026-12-21 | Clicking the overlay to cancel breaks dictation until restart |
| 844 | 2026-02-17 | Can't use Super as modifier on Ubuntu; handy-keys errors |
| 102 | 2025-09-04 | Shortcut not working Ubuntu 22.04 (45 comments) |
| 502 | 2025-12-30 | Pastes old clipboard instead of transcript (94 comments) |
| 2113 | 2026-09-19 | ALSA capture stalls after overrun |
| 2387 | 2026-11-02 | Bluetooth mic silent on A2DP→HFP switch |
| 1973 | 2026-08-25 | Leaked PipeWire playback streams freeze system video |
| 1784 | 2026-07-24 | Icon switching logs GNOME Shell pixbuf errors |
| 2560 / 2622 | 2026-11 / 12 | AppImage update leaves old process / RPM unsigned |

Lessons for v2: open the RemoteDesktop session lazily and persist its token; never offer a method the probe rejects; take the paste chord's keycodes from the live keymap; use layer-shell with a NULL output; restore the clipboard on read, not after a fixed delay; keep one long-lived audio stream.

## 5. Gaps and unverified items

- GNOME 51 GlobalShortcuts: chord or modifier-only `Deactivated` after the 51.rc fixes. Needs a test on GNOME 51.
- KDE: modifier-only portal triggers; whether the input-only RemoteDesktop fix is in 6.8.x or 6.9.
- COSMIC: custom shortcuts with release; layer-shell and virtual-keyboard filtering for sandboxed clients.
- Hyprland, Sway, KDE: which globals are filtered for security-context (Flatpak) clients. Only niri is confirmed [R24].
- Mutter `ei_text` support timeline [R30].
- Nothing was injected or bound on this machine (read-only probe by instruction). Hold-to-talk and paste were **not** exercised end to end.

## References

- R1 Local read-only probe, this machine, 2026-12-24: `hyprctl version` (0.56.2, built 2026-08-05); `busctl --user introspect org.freedesktop.portal.Desktop` (GlobalShortcuts v1, InputCapture v1, ScreenCast, Registry; no RemoteDesktop, Clipboard or Background); `/usr/share/xdg-desktop-portal/portals/hyprland.portal`; `WAYLAND_DEBUG=1 wl-paste` globals list; `pactl info`, `pactl list short sources`; `pacman -Q` (xdg-desktop-portal 1.22.1, xdph 1.4.1, pipewire 1.6.9, wireplumber 0.5.18, libei 1.6.0, gtk4-layer-shell 1.3.0, libportal 0.11.0, wtype 0.4, wl-clipboard 2.3.0); `getfacl /dev/uinput` (user ACL from `60-steam-input.rules`, `60-sunshine.rules`); `ls -l /dev/input/event0`; `groups`; `systemctl --user list-units` (uwsm, xdg-desktop-autostart.target); `busctl --user list` (quickshell owns StatusNotifierWatcher).
- R2 xdg-desktop-portal-gnome NEWS (51.0), https://github.com/GNOME/xdg-desktop-portal-gnome/blob/main/NEWS — accessed 2026-12-24
- R3 heka-vault/ghost #182 (GNOME portal F9 timings), https://github.com/heka-vault/ghost/issues/182 — 2026-11-25
- R4 LiveTyper PR #6 (GNOME 50.1, xdpg 50.0: chord no Deactivated, RemoteDesktop token, XWayland clipboard), https://github.com/franklima260/LiveTyper/pull/6 — 2026-11-16
- R5 tetutaro/koe PR #1 (GNOME Shell 50.1, modifier-only Activated only), https://github.com/tetutaro/koe/pull/1 — 2026-12-21
- R6 Handy #1236 (GNOME 49 portal broken for host apps), https://github.com/cjpais/Handy/issues/1236 — closed 2026-04-06
- R7 sims1253/starling PR #425 (portal ≥1.19 needs .desktop; Registry; system check), https://github.com/sims1253/starling/pull/425 — 2026-10-10
- R8 KDE bug 484525 (fixed in Plasma 6.8.4), https://bugs.kde.org/show_bug.cgi?id=484525 — 2026-11-23
- R9 xdg-desktop-portal-kde commit log (remotedesktop.cpp, globalshortcuts.cpp), https://github.com/KDE/xdg-desktop-portal-kde/commits/master — accessed 2026-12-24
- R10 Hyprland wiki, binds/globals.md, flags.md, _index.md, https://github.com/hyprwm/hyprland-wiki/tree/main/content/configuring/core/binds — accessed 2026-12-24
- R11 xdg-desktop-portal-wlr source (`src/remotedesktop/remotedesktop.c`: keycode ENOTSUP; `src/` dirs), https://github.com/emersion/xdg-desktop-portal-wlr — v0.9.0, 2026-11-12
- R12 niri docs, Global Shortcuts, https://niri-wm.github.io/niri/Global-Shortcuts.html — accessed 2026-12-24
- R13 niri docs, Key Bindings (press/release, modifier triggers), https://github.com/niri-wm/niri/blob/main/docs/wiki/Configuration:-Key-Bindings.md — accessed 2026-12-24; v26.04 released 2026-04-25
- R14 Handy #1870 (shortcuts never fire on niri), https://github.com/cjpais/Handy/issues/1870 — closed 2026-08-07
- R15 xdg-desktop-portal-cosmic #4, https://github.com/pop-os/xdg-desktop-portal-cosmic/issues/4 (open since 2023-05-13); cosmic-epoch #4082, https://github.com/pop-os/cosmic-epoch/issues/4082 (2026-12-13); `data/cosmic.portal` and `src/remote_desktop_ei.rs` in the same repo — accessed 2026-12-24
- R16 xx-hotkey-v1 reference, https://wayland.app/protocols/xx-hotkey-v1 — accessed 2026-12-24
- R17 Hyprland PR #16407 (implement xx-hotkey-v1), https://github.com/hyprwm/Hyprland/pull/16407 — merged 2026-10-26; releases v0.57.0 2026-10-28, v0.57.2 2026-11-09
- R18 niri PR #4145 (xx-hotkey-v1), https://github.com/niri-wm/niri/pull/4145 — merged 2026-12-18
- R19 handy-keys README, https://github.com/handy-computer/handy-keys — 0.3.6, 2026-12-04
- R20 Handy #844, https://github.com/cjpais/Handy/issues/844 — 2026-02-17
- R21 tauri-apps/global-hotkey CHANGELOG and Cargo.toml, https://github.com/tauri-apps/global-hotkey — 0.11.0, 2026-12-03
- R22 Flatpak sandbox permissions, https://docs.flatpak.org/en/latest/sandbox-permissions.html ; flatpak #5459, https://github.com/flatpak/flatpak/issues/5459 ; https://discourse.flathub.org/t/support-for-device-input/6645 — accessed 2026-12-24
- R23 Snap uinput interface, https://snapcraft.io/docs/uinput-interface ; raw-input, https://snapcraft.io/docs/raw-input-interface — accessed 2026-12-24
- R24 niri source: `src/niri.rs` (`client_is_unrestricted` filters for layer-shell, data-control, virtual keyboard/pointer, xx-hotkey, input-method, foreign-toplevel); `src/dbus/` listing, https://github.com/niri-wm/niri/tree/main/src — accessed 2026-12-24
- R25 voxtype docs (USER_MANUAL compositor keybindings; TROUBLESHOOTING modifier interference), https://github.com/peteonrails/voxtype/tree/main/docs — accessed 2026-12-24
- R26 Handy README, Linux notes, https://github.com/cjpais/Handy — v0.10.3, 2026-12-07
- R27 Handy #2601 (GNOME RemoteDesktop prompt; XTest under XWayland also prompts), https://github.com/cjpais/Handy/issues/2601 — 2026-12-02
- R28 Handy #1742, https://github.com/cjpais/Handy/issues/1742 (2026-07-21); #2723, https://github.com/cjpais/Handy/issues/2723 (2026-12-19)
- R29 LocalFlow PR #68 (reis + portal restore token + xkb mapping), https://github.com/ajbarryiii/LocalFlow/pull/68 — 2026-10-25
- R30 libei `ei_text`, https://libinput.pages.freedesktop.org/libei/interfaces/ei_text/index.html ; libei 1.6 announcement (PlanetGnome mirror), https://chat.macaw.me/community/news.movim.eu/PlanetGnome/urn-uuid-236ae64c-11c6-5d5c-b321-6230d3fe3ce7 — May 2026
- R31 KDE portal permissions (kde-authorized, Plasma 6.3), https://develop.kde.org/docs/administration/portal-permissions/ — accessed 2026-12-24
- R32 KDE bug 480235, https://bugs.kde.org/show_bug.cgi?id=480235 — last change 2026-04-13
- R33 xdph PR #448 (RemoteDesktop), https://github.com/hyprwm/xdg-desktop-portal-hyprland/pull/448 — open, 2026-10-30; releases, https://github.com/hyprwm/xdg-desktop-portal-hyprland/releases
- R34 virtual-keyboard-unstable-v1 support table, https://wayland.app/protocols/virtual-keyboard-unstable-v1 — accessed 2026-12-24
- R35 KDE bug 497774 (virtual keyboard for wtype), https://bugs.kde.org/show_bug.cgi?id=497774 — CONFIRMED, 2026-08-20
- R36 wtype #71, https://github.com/atx/wtype/issues/71 ; R36b COSMIC dictation notes, https://codeshrew.github.io/ai-lab-notes/posts/2026-02-11_voice-dictation-cosmic-wayland — 2026-02-11
- R37 ext-data-control-v1 support table, https://wayland.app/protocols/ext-data-control-v1 — accessed 2026-12-24
- R38 wl-copy(1), https://man.archlinux.org/man/extra/wl-clipboard/wl-copy.1.en — accessed 2026-12-24
- R39 KDE bug 511511, https://bugs.kde.org/show_bug.cgi?id=511511 — accessed 2026-12-24
- R40 wlr-layer-shell-unstable-v1 (support table, NULL output, keyboard_interactivity), https://wayland.app/protocols/wlr-layer-shell-unstable-v1 — accessed 2026-12-24
- R41 hyperwhisper PR #3208, https://github.com/ray-amjad/hyperwhisper-app/pull/3208 ; wanderlay, https://github.com/tilacog/wanderlay — accessed 2026-12-24
- R42 Handy PR #1397 (GNOME Shell extension), https://github.com/cjpais/Handy/pull/1397 — open, 2026-05-13
- R43 Handy #1375, https://github.com/cjpais/Handy/issues/1375 — 2026-05-10
- R44 cpal CHANGELOG and Cargo.toml, https://github.com/RustAudio/cpal/blob/master/CHANGELOG.md — 0.18.0 2026-06-06, 0.18.2 2026-08-16
- R45 Handy #2113, #2387, #1973, https://github.com/cjpais/Handy/issues — 2026-09-19 / 2026-11-02 / 2026-08-25
- R46 OMG! Ubuntu, GNOME status icons, https://www.omgubuntu.co.uk/2024/08/gnome-official-status-icons-extension — 2024-08; Fedora Workstation #246, https://pagure.io/fedora-workstation/issue/246 ; Obsidian/Electron tray regression, https://forum.obsidian.md/t/linux-tray-icon-is-a-dead-placeholder-obsidian-1-13-7-bundles-electron-43-3-0-fixed-upstream-in-43-4-1/117750 — 2026
- R47 cosmic-applets (`cosmic-applet-status-area`), https://github.com/pop-os/cosmic-applets ; sway `swaybar/tray`, https://github.com/swaywm/sway — accessed 2026-12-24
- R48 xfce4-statusnotifier-plugin (merged into panel 4.15), https://docs.xfce.org/panel-plugins/xfce4-statusnotifier-plugin ; i3 #2088, https://github.com/i3/i3/issues/2088 ; snixembed(1), https://man.archlinux.org/man/snixembed.1.en
- R49 Handy #1784, https://github.com/cjpais/Handy/issues/1784 — 2026-07-24
- R50 uwsm, https://github.com/Vladimir-csp/uwsm ; systemd-xdg-autostart-generator(8), https://man.archlinux.org/man/systemd-xdg-autostart-generator.8.en ; niri `resources/niri.service`, https://github.com/niri-wm/niri ; cosmic-session `src/main.rs`, https://github.com/pop-os/cosmic-session — accessed 2026-12-24
- R51 host.portal.Registry, https://flatpak.github.io/xdg-desktop-portal/docs/doc-org.freedesktop.host.portal.Registry.html — accessed 2026-12-24
- R52 Electron globalShortcut (Wayland portal, `GlobalShortcutsPortal`), https://www.electronjs.org/docs/latest/api/global-shortcut ; electron #38288, https://github.com/electron/electron/issues/38288 — accessed 2026-12-24
- R53 Handy #502, #2072, #2004, #2006, https://github.com/cjpais/Handy/issues — 2025-12-30 / 2026-09-12 / 2026-08-30 / 2026-08-30
- R54 Handy `src-tauri/Cargo.toml`, https://github.com/cjpais/Handy/blob/main/src-tauri/Cargo.toml — accessed 2026-12-24
- R55 Handy, Ubuntu 26.04 GNOME Wayland guide, https://github.com/cjpais/Handy/tree/main/docs/troubleshooting/ubuntu-26-04-gnome-wayland — accessed 2026-12-24
- R56 crates.io API, `https://crates.io/api/v1/crates/<name>` (max_stable_version, updated_at) — queried 2026-12-24
- R57 WirePlumber policy-node.lua (`stream.capture.sink` links the sink monitor), https://gitlab.freedesktop.org/julian/wireplumber/-/blob/f8ced47a1a9595b32c59ece24b864bafbdcc74fe/src/scripts/policy-node.lua — accessed 2026-12-24
- R58 ashpd source (`client/src/desktop/*`, `client/src/registry.rs`), https://github.com/bilelmoussaoui/ashpd — 0.14.3, 2026-11-21
- R59 Handy open issues/PRs (`gh issue list -R cjpais/Handy --search "wayland OR linux …"`), https://github.com/cjpais/Handy/issues ; meta tracker #1555, https://github.com/cjpais/Handy/issues/1555 (closed 2026-11-13) — queried 2026-12-24
