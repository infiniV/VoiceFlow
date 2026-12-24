use crate::hypr_binds::{HOLD_SHORTCUT, HoldBinds};
use vf_core::{
    Capabilities, CapabilityReport, CheckRow, CheckState, Chord, ClipboardMethod, Compositor, Fix, HotkeyMethod,
    InjectMethod, Key, MethodPref, NamedKey, OverlayMethod, Session, Settings,
};

const UINPUT_RULE: &str = "echo 'KERNEL==\"uinput\", SUBSYSTEM==\"misc\", TAG+=\"uaccess\", \
OPTIONS+=\"static_node=uinput\"' | sudo tee /etc/udev/rules.d/70-voiceflow-uinput.rules && sudo udevadm control \
--reload && sudo udevadm trigger --name-match=uinput";

/// One row per capability, with a concrete `Fix` for each missing one.
pub fn report(caps: &Capabilities, settings: &Settings) -> CapabilityReport {
    report_with_binds(caps, settings, None)
}

/// `report`, given what `hypr_binds::query` found in the user's Hyprland binds (None: not asked or not Hyprland).
pub fn report_with_binds(caps: &Capabilities, settings: &Settings, hold: Option<HoldBinds>) -> CapabilityReport {
    let rows = vec![
        hotkey_row(caps, settings, hold),
        paste_row(caps),
        clipboard_row(caps),
        overlay_row(caps, settings),
        tray_row(caps),
        loopback_row(caps),
    ];
    CapabilityReport { caps: caps.clone(), rows }
}

fn row(
    capability: &str,
    method: Option<String>,
    state: CheckState,
    why: impl Into<String>,
    fix: Option<Fix>,
) -> CheckRow {
    CheckRow { capability: capability.into(), method, state, why: why.into(), fix }
}

fn name<T: std::fmt::Debug>(m: T) -> Option<String> {
    Some(format!("{m:?}"))
}

fn compositor(caps: &Capabilities) -> Option<&Compositor> {
    match &caps.session {
        Session::Wayland { compositor } => Some(compositor),
        _ => None,
    }
}

fn hotkey_row(caps: &Capabilities, settings: &Settings, hold: Option<HoldBinds>) -> CheckRow {
    let chord = settings.hotkeys.hold.clone().unwrap_or_else(|| Chord(vec![Key::F(9)]));
    let method = match settings.hotkeys.method {
        MethodPref::Force(m) if !caps.hotkey.contains(&m) => {
            return row(
                "hotkey",
                name(m),
                CheckState::Missing,
                format!("{m:?} was chosen in settings but is not available in this session"),
                missing_hotkey_fix(caps),
            );
        }
        MethodPref::Force(m) => Some(m),
        MethodPref::Auto => caps.hotkey.first().copied(),
    };
    let Some(method) = method else {
        return row("hotkey", None, CheckState::Missing, "No way to hear a global hotkey", missing_hotkey_fix(caps));
    };
    let single_key = chord.0.len() == 1 && !chord.0[0].is_modifier();
    let modifier_only = chord.0.iter().all(|k| k.is_modifier());
    let comp = compositor(caps);
    let (state, why, fix) = match method {
        HotkeyMethod::XxHotkey if modifier_only => (
            CheckState::Degraded,
            format!("{chord} is modifier-only, which xx-hotkey only reports as a tap: tap to start and stop"),
            None,
        ),
        HotkeyMethod::Portal if comp == Some(&Compositor::Gnome) && !single_key => (
            CheckState::Degraded,
            format!(
                "Hold-to-talk unavailable on GNOME with {chord}; using tap to start/stop (use a single key like F9 for hold)"
            ),
            None,
        ),
        HotkeyMethod::Portal if comp == Some(&Compositor::Hyprland) && hold.is_some_and(|h| h.press && h.release) => (
            CheckState::Ok,
            if modifier_only {
                format!(
                    "Bound in your Hyprland config. {chord} is modifier-only, and Hyprland can drop its release, so \
                     it may act like a toggle: a chord with a normal key (like Ctrl+Space) holds reliably"
                )
            } else {
                "Bound in your Hyprland config".into()
            },
            None,
        ),
        HotkeyMethod::Portal if comp == Some(&Compositor::Hyprland) && hold.is_some_and(|h| h.press) => (
            CheckState::Degraded,
            "Bound in your Hyprland config without the release line, so holding acts like a toggle: add both lines"
                .into(),
            Some(bind_snippet(caps, &chord)),
        ),
        HotkeyMethod::Portal if comp == Some(&Compositor::Hyprland) => (
            CheckState::Degraded,
            "Hyprland lets the user, not the app, bind the key: add these lines to the Hyprland config".into(),
            Some(bind_snippet(caps, &chord)),
        ),
        HotkeyMethod::Portal => (CheckState::Ok, "Desktop global shortcut".into(), None),
        HotkeyMethod::Evdev => (CheckState::Ok, "Reading keyboards through /dev/input".into(), None),
        HotkeyMethod::CompositorBind => (
            CheckState::Degraded,
            "No global-shortcut API here: bind the key in the desktop config".into(),
            Some(bind_snippet(caps, &chord)),
        ),
        _ => (CheckState::Ok, "Native global hotkey".into(), None),
    };
    row("hotkey", name(method), state, why, fix)
}

fn missing_hotkey_fix(caps: &Capabilities) -> Option<Fix> {
    Some(match caps.session {
        Session::MacOs => accessibility_fix(),
        Session::Windows => Fix::Link {
            label: "Windows hotkeys".into(),
            url: "https://learn.microsoft.com/windows/win32/winmsg/about-hooks".into(),
        },
        _ => Fix::Command {
            label: "Let VoiceFlow read keyboards (log out and back in afterwards; any app of yours can then read every key)"
                .into(),
            cmd: "sudo usermod -aG input $USER".into(),
            needs_root: true,
        },
    })
}

fn accessibility_fix() -> Fix {
    Fix::OpenSettings { label: "Allow VoiceFlow under Accessibility".into(), pane: "Privacy_Accessibility".into() }
}

/// Compositor config lines that drive `voiceflow ptt`: hold where the compositor reports release, toggle elsewhere.
fn bind_snippet(caps: &Capabilities, chord: &Chord) -> Fix {
    let (label, text) = match (&caps.session, compositor(caps)) {
        // The portal's global shortcut needs no `voiceflow` on PATH and reports both press and release.
        (_, Some(Compositor::Hyprland)) if caps.hotkey.contains(&HotkeyMethod::Portal) => {
            let keys = hypr_keys(chord);
            (
                "Add to ~/.config/hypr/bindings.lua",
                format!(
                    "hl.bind(\"{keys}\", hl.dsp.global(\"{HOLD_SHORTCUT}\"), {{ description = \"VoiceFlow: hold to dictate\" }})\n\
                     hl.bind(\"{keys}\", hl.dsp.global(\"{HOLD_SHORTCUT}\"), {{ release = true, description = \"VoiceFlow: release\" }})"
                ),
            )
        }
        (_, Some(Compositor::Hyprland)) => {
            let keys = hypr_keys(chord);
            (
                "Add to ~/.config/hypr/bindings.lua",
                format!(
                    "hl.bind(\"{keys}\", hl.dsp.exec_cmd(\"voiceflow ptt start\"))\n\
                     hl.bind(\"{keys}\", hl.dsp.exec_cmd(\"voiceflow ptt stop\"), {{ release = true }})"
                ),
            )
        }
        (_, Some(Compositor::Sway)) | (Session::X11 { .. }, _) => {
            let keys = sway_keys(chord);
            (
                "Add to ~/.config/sway/config (i3: ~/.config/i3/config)",
                format!("bindsym {keys} exec voiceflow ptt start\nbindsym --release {keys} exec voiceflow ptt stop"),
            )
        }
        (_, Some(Compositor::Niri)) => (
            "Add inside binds { } in ~/.config/niri/config.kdl",
            format!("{} {{ spawn \"voiceflow\" \"ptt\" \"toggle\"; }}", niri_keys(chord)),
        ),
        _ => (
            "Add a custom keyboard shortcut in the desktop settings (it toggles: press once to start, again to stop)",
            "voiceflow ptt toggle".to_string(),
        ),
    };
    Fix::Snippet { label: label.into(), text }
}

fn keysym(k: NamedKey) -> &'static str {
    match k {
        NamedKey::Space => "space",
        NamedKey::Insert => "Insert",
        NamedKey::Pause => "Pause",
        NamedKey::ScrollLock => "Scroll_Lock",
        NamedKey::CapsLock => "Caps_Lock",
        NamedKey::RightCtrl => "Control_R",
        NamedKey::RightAlt => "Alt_R",
        NamedKey::Escape => "Escape",
        NamedKey::Enter => "Return",
        NamedKey::Tab => "Tab",
    }
}

fn key_name(k: Key) -> String {
    match k {
        Key::F(n) => format!("F{n}"),
        Key::Char(c) => c.to_ascii_lowercase().to_string(),
        Key::Named(n) => keysym(n).to_string(),
        m => format!("{m}"),
    }
}

/// A modifier-only chord binds its last modifier as a keysym (`CTRL + Super_L`).
fn split_chord(chord: &Chord) -> (Vec<Key>, String) {
    let mut keys = chord.0.clone();
    let last = keys.pop().unwrap_or(Key::F(9));
    let key = match last {
        Key::Ctrl => "Control_L".into(),
        Key::Shift => "Shift_L".into(),
        Key::Alt => "Alt_L".into(),
        Key::Super => "Super_L".into(),
        k => key_name(k),
    };
    (keys, key)
}

fn hypr_keys(chord: &Chord) -> String {
    let (mods, key) = split_chord(chord);
    let mut parts: Vec<String> = mods.iter().map(|m| m.to_string().to_uppercase()).collect();
    parts.push(key);
    parts.join(" + ")
}

fn sway_keys(chord: &Chord) -> String {
    let (mods, key) = split_chord(chord);
    let mut parts: Vec<String> =
        mods.iter().map(|m| if *m == Key::Super { "Mod4".to_string() } else { m.to_string() }).collect();
    parts.push(key);
    parts.join("+")
}

fn niri_keys(chord: &Chord) -> String {
    let (mods, key) = split_chord(chord);
    let mut parts: Vec<String> = mods.iter().map(|m| m.to_string()).collect();
    parts.push(key);
    parts.join("+")
}

fn paste_row(caps: &Capabilities) -> CheckRow {
    let Some(&method) = caps.inject.first() else {
        let fix = match caps.session {
            Session::MacOs => accessibility_fix(),
            _ => Fix::Command {
                label: "Allow VoiceFlow to send the paste keystroke through /dev/uinput".into(),
                cmd: UINPUT_RULE.into(),
                needs_root: true,
            },
        };
        return row("paste", None, CheckState::Missing, "No way to send the paste keystroke", Some(fix));
    };
    let (state, why) = match method {
        InjectMethod::RemoteDesktop => (CheckState::Ok, "Desktop remote-input portal; asks once on first paste"),
        InjectMethod::VirtualKeyboard => (CheckState::Ok, "Wayland virtual keyboard"),
        InjectMethod::Uinput => (CheckState::Ok, "Kernel virtual keyboard (/dev/uinput)"),
        InjectMethod::WtypeBin => (CheckState::Degraded, "Through the external wtype program"),
        _ => (CheckState::Ok, "Native keystroke injection"),
    };
    row("paste", name(method), state, why, None)
}

fn clipboard_row(caps: &Capabilities) -> CheckRow {
    let wayland = compositor(caps).is_some();
    let Some(&method) = caps.clipboard.first() else {
        return row(
            "clipboard",
            None,
            CheckState::Missing,
            "No clipboard access without a focused window",
            Some(Fix::Link {
                label: "Install wl-clipboard (provides wl-copy)".into(),
                url: "https://github.com/bugaevc/wl-clipboard".into(),
            }),
        );
    };
    let (state, why) = match method {
        ClipboardMethod::DataControl => (CheckState::Ok, "Wayland data-control, no focus needed"),
        ClipboardMethod::Portal => (CheckState::Ok, "Clipboard portal on the remote-input session"),
        ClipboardMethod::X11 if wayland => (CheckState::Degraded, "X11 clipboard through XWayland"),
        ClipboardMethod::WlCopyBin => (CheckState::Degraded, "Through the external wl-copy program"),
        _ => (CheckState::Ok, "Native clipboard"),
    };
    row("clipboard", name(method), state, why, None)
}

fn overlay_row(caps: &Capabilities, settings: &Settings) -> CheckRow {
    if !settings.ui.overlay {
        return row("overlay", name(caps.overlay), CheckState::Ok, "Turned off in settings", None);
    }
    let wayland = compositor(caps).is_some();
    let (state, why, fix) = match caps.overlay {
        OverlayMethod::None => {
            let fix = if compositor(caps) == Some(&Compositor::Gnome) {
                Fix::Link {
                    label: "GNOME Shell has no layer-shell; recording state shows in the tray".into(),
                    url: "https://wayland.app/protocols/wlr-layer-shell-unstable-v1".into(),
                }
            } else {
                Fix::Link {
                    label: "Needs a compositor with wlr-layer-shell and a build with gtk-layer-shell".into(),
                    url: "https://github.com/wmww/gtk-layer-shell".into(),
                }
            };
            (CheckState::Missing, "No always-on-top surface that never takes focus", Some(fix))
        }
        OverlayMethod::X11OverrideRedirect if wayland => (CheckState::Degraded, "XWayland window above others", None),
        OverlayMethod::LayerShell => (CheckState::Ok, "Layer-shell overlay, click-through, never focused", None),
        _ => (CheckState::Ok, "Floating window that never takes focus", None),
    };
    row("overlay", name(caps.overlay), state, why, fix)
}

fn tray_row(caps: &Capabilities) -> CheckRow {
    if caps.tray {
        return row("tray", Some("StatusNotifierItem".into()), CheckState::Ok, "Tray host present", None);
    }
    let fix = match (&caps.session, compositor(caps)) {
        (_, Some(Compositor::Gnome)) => Fix::Link {
            label: "Install the AppIndicator extension".into(),
            url: "https://extensions.gnome.org/extension/615/appindicator-support/".into(),
        },
        (Session::X11 { .. }, _) => Fix::Link {
            label: "Run snixembed so an XEmbed tray shows the icon".into(),
            url: "https://git.sr.ht/~steef/snixembed".into(),
        },
        _ => Fix::Snippet {
            label: "Run a bar with a tray, e.g. waybar with its tray module".into(),
            text: "\"modules-right\": [\"tray\"]".into(),
        },
    };
    row("tray", None, CheckState::Missing, "No StatusNotifierItem host is running", Some(fix))
}

fn loopback_row(caps: &Capabilities) -> CheckRow {
    if caps.loopback {
        return row("loopback", None, CheckState::Ok, "System audio can be recorded for meetings", None);
    }
    let fix = match caps.session {
        Session::MacOs => Fix::OpenSettings {
            label: "Allow VoiceFlow under Screen Recording".into(),
            pane: "Privacy_ScreenCapture".into(),
        },
        _ => Fix::Link {
            label: "Install PipeWire with pipewire-pulse".into(),
            url: "https://docs.pipewire.org/page_overview.html".into(),
        },
    };
    row("loopback", None, CheckState::Missing, "No PipeWire or PulseAudio server for system audio", Some(fix))
}
