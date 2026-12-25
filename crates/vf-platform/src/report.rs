use crate::hypr_binds::{HoldBinds, KeyUp};
use vf_core::{
    Capabilities, CapabilityReport, CheckRow, CheckState, Chord, ClipboardMethod, Compositor, Fix, HotkeyMethod,
    Hotkeys, InjectMethod, Key, MethodPref, NamedKey, OverlayMethod, Session, Settings,
};
use vf_input::{Reach, Route};

const UINPUT_RULE: &str = "echo 'KERNEL==\"uinput\", SUBSYSTEM==\"misc\", TAG+=\"uaccess\", \
OPTIONS+=\"static_node=uinput\"' | sudo tee /etc/udev/rules.d/70-voiceflow-uinput.rules && sudo modprobe uinput && \
sudo udevadm control --reload && sudo udevadm trigger --name-match=uinput";
/// For a rule that is there and does nothing: the kernel module is not loaded, or udev has not applied it.
const UINPUT_WAKE: &str =
    "sudo modprobe uinput && sudo udevadm control --reload && sudo udevadm trigger --name-match=uinput";

/// What is only known while the app runs.
#[derive(Debug, Clone, Default)]
pub struct Live {
    /// What `hypr_binds::query` found in the user's Hyprland settings (None: not asked or not Hyprland).
    pub binds: Option<HoldBinds>,
    pub reach: Reach,
    pub paste: Option<PasteNow>,
}

/// One row per capability, with a concrete `Fix` for each missing one.
pub fn report(caps: &Capabilities, settings: &Settings) -> CapabilityReport {
    report_live(caps, settings, &Live::default())
}

pub fn report_live(caps: &Capabilities, settings: &Settings, live: &Live) -> CapabilityReport {
    let rows = vec![
        hotkey_row(caps, settings, live),
        paste_row(caps, &live.paste.unwrap_or_else(|| PasteNow::of(caps))),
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

/// macOS has not allowed VoiceFlow to hear or press keys, or has stopped.
pub fn waits_for_permission(caps: &Capabilities) -> bool {
    caps.session == Session::MacOs && caps.hotkey.is_empty()
}

fn hotkey_row(caps: &Capabilities, settings: &Settings, live: &Live) -> CheckRow {
    if waits_for_permission(caps) {
        let why =
            "macOS doesn't let VoiceFlow hear your key yet. The key works as soon as you allow it, without a restart.";
        return row("hotkey", None, CheckState::Missing, why, Some(accessibility_fix()));
    }
    let chord = settings.hotkeys.hold.clone().unwrap_or_else(|| Chord(vec![Key::F(9)]));
    let method = match settings.hotkeys.method {
        MethodPref::Force(m) if !caps.hotkey.contains(&m) => {
            return row(
                "hotkey",
                name(m),
                CheckState::Missing,
                "An older version set one fixed way to hear your key, and it doesn't work here. In Settings, under Rarely needed, let VoiceFlow decide.",
                missing_hotkey_fix(caps),
            );
        }
        MethodPref::Force(m) => Some(m),
        // The one that runs: the first choice may have failed to start.
        MethodPref::Auto if live.reach.method.is_some() => live.reach.method,
        MethodPref::Auto => caps.hotkey.first().copied(),
    };
    let Some(method) = method else {
        return row(
            "hotkey",
            None,
            CheckState::Missing,
            "VoiceFlow can't hear your key on this desktop.",
            missing_hotkey_fix(caps),
        );
    };
    let single_key = chord.0.len() == 1 && !chord.0[0].is_modifier();
    let comp = compositor(caps);
    let hold = live.binds;
    let (state, why, fix) = match method {
        HotkeyMethod::WaylandHotkey => wayland_hotkey(caps, &chord, live),
        HotkeyMethod::Portal
            if comp != Some(&Compositor::Hyprland)
                && !vf_input::portal_can_ask_for(&chord)
                && live.reach.given.is_none() =>
        {
            let desktop = match comp {
                Some(Compositor::Gnome) => "GNOME",
                Some(Compositor::Kde) => "KDE",
                _ => "this desktop",
            };
            (
                CheckState::Degraded,
                format!("VoiceFlow can't ask {desktop} for {chord}. Pick a key like F9 instead."),
                None,
            )
        }
        HotkeyMethod::Portal if comp == Some(&Compositor::Gnome) && !single_key => (
            CheckState::Degraded,
            format!(
                "GNOME doesn't say when {chord} is let go, so tap it to start and tap it again to finish. A single key like F9 can also be held."
            ),
            None,
        ),
        HotkeyMethod::Portal if comp == Some(&Compositor::Hyprland) && hold.is_some_and(|h| h.press) => {
            if hold.is_some_and(|h| h.release == KeyUp::Always) {
                (CheckState::Ok, "Works. Tap it or hold it.".into(), None)
            } else {
                (CheckState::Degraded, REPLACE_LINES.into(), Some(bind_snippet(caps, &chord)))
            }
        }
        HotkeyMethod::Portal if comp == Some(&Compositor::Hyprland) => (
            CheckState::Degraded,
            "On Hyprland you connect the key yourself. Add these lines to your Hyprland settings file.".into(),
            Some(bind_snippet(caps, &chord)),
        ),
        HotkeyMethod::Portal => (CheckState::Ok, "Works. Tap it or hold it.".into(), None),
        HotkeyMethod::Evdev => (CheckState::Ok, "Works. Tap it or hold it.".into(), None),
        HotkeyMethod::CompositorBind if comp == Some(&Compositor::Niri) && chord.key().is_none() => {
            (CheckState::Degraded, format!("niri can't use {chord}. Pick a key like F9 instead."), None)
        }
        HotkeyMethod::CompositorBind => (
            CheckState::Degraded,
            "This desktop can't pass your key to VoiceFlow by itself. Connect it in the desktop's own settings.".into(),
            Some(bind_snippet(caps, &chord)),
        ),
        _ => (CheckState::Ok, "Works. Tap it or hold it.".into(), None),
    };
    row("hotkey", name(method), state, why, fix)
}

const REPLACE_LINES: &str = "Hyprland doesn't always say when your key is let go, so the text can come late. Replace the VoiceFlow lines in your Hyprland settings file with these.";

/// The key asked for straight from the compositor, with the user's own lines as the way round a refusal.
fn wayland_hotkey(caps: &Capabilities, chord: &Chord, live: &Live) -> (CheckState, String, Option<Fix>) {
    const WORKS: &str = "Works. Tap it or hold it.";
    let lines = live.binds.filter(|b| b.press);
    let every_release = lines.is_some_and(|b| b.release == KeyUp::Always);
    // The doctor asks for nothing. Lines for VoiceFlow would be in the way, so it answers as if refused.
    let route = live.reach.route.unwrap_or(if lines.is_some() { Route::Taken } else { Route::Direct });
    match route {
        Route::Direct => (CheckState::Ok, WORKS.into(), None),
        Route::Taken if every_release => (
            CheckState::Ok,
            format!("{WORKS} You can delete the VoiceFlow lines from your Hyprland settings file. The key works without them."),
            None,
        ),
        Route::Taken if lines.is_some() || live.reach.line_heard => (
            CheckState::Degraded,
            "Works, but the text can come late. Delete the VoiceFlow lines from your Hyprland settings file. The key works better without them."
                .into(),
            None,
        ),
        Route::Taken => (
            CheckState::Degraded,
            format!(
                "Something else already uses {chord}, most likely a line in your Hyprland settings file. Delete that line, or pick another key in Settings."
            ),
            None,
        ),
        Route::NotOffered if every_release => (CheckState::Ok, WORKS.into(), None),
        Route::NotOffered if lines.is_some() => {
            (CheckState::Degraded, REPLACE_LINES.into(), Some(bind_snippet(caps, chord)))
        }
        Route::NotOffered if live.reach.line_heard => (CheckState::Ok, WORKS.into(), None),
        Route::NotOffered => (
            CheckState::Degraded,
            format!(
                "Hyprland doesn't pass {chord} to apps by itself. Pick a key like F9 in Settings, or add these lines to your Hyprland settings file."
            ),
            Some(bind_snippet(caps, chord)),
        ),
    }
}

fn missing_hotkey_fix(caps: &Capabilities) -> Option<Fix> {
    Some(match caps.session {
        Session::MacOs => accessibility_fix(),
        Session::Windows => Fix::Link {
            label: "About keys on Windows".into(),
            url: "https://learn.microsoft.com/windows/win32/winmsg/about-hooks".into(),
        },
        _ => Fix::Command {
            label: "Let VoiceFlow hear the keyboard. Log out and back in afterwards. Every app you run can then hear every key"
                .into(),
            cmd: "sudo usermod -aG input $USER".into(),
            needs_root: true,
        },
    })
}

fn accessibility_fix() -> Fix {
    Fix::OpenSettings {
        label: "In Privacy & Security, open Accessibility and turn VoiceFlow on. From macOS 27.3 the page is called System & App Protection Override."
            .into(),
        pane: "Privacy_Accessibility".into(),
    }
}

/// Compositor config lines that drive `voiceflow ptt`: hold where the compositor reports release, toggle elsewhere.
fn bind_snippet(caps: &Capabilities, chord: &Chord) -> Fix {
    let (label, text) = match (&caps.session, compositor(caps)) {
        // The portal's global shortcut needs no `voiceflow` on PATH and reports both press and release.
        (_, Some(Compositor::Hyprland)) if caps.hotkey.contains(&HotkeyMethod::Portal) => {
            let keys = Hotkeys { hold: Some(chord.clone()), ..Hotkeys::default() };
            let target = vf_input::BindTarget::Global(vf_input::app_id());
            (
                "Add to ~/.config/hypr/bindings.lua",
                vf_input::hyprland_snippet(&keys, target, vf_input::HyprSyntax::Lua).unwrap_or_default(),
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
            "Add inside binds { } in ~/.config/niri/config.kdl. Tap the key to start and tap it again to finish",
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

/// What the paste row can say only of this moment.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PasteNow {
    /// One of the methods can press the keys: it needs no permission or has it, and it knows where they are.
    pub works: bool,
    /// The rule that lets VoiceFlow paste is installed, whether or not it is active.
    pub rule: bool,
}

impl PasteNow {
    /// What is certain without asking anybody.
    pub fn of(caps: &Capabilities) -> PasteNow {
        PasteNow { works: caps.inject.first().is_some_and(|m| *m != InjectMethod::RemoteDesktop), rule: false }
    }

    /// Looks for the rule of the deb and rpm, or the one from the fix.
    pub fn new(works: bool) -> PasteNow {
        let dirs = ["/usr/lib/udev/rules.d", "/lib/udev/rules.d", "/etc/udev/rules.d"];
        let rule = dirs.iter().any(|d| std::path::Path::new(d).join("70-voiceflow-uinput.rules").is_file());
        PasteNow { works, rule }
    }
}

pub fn paste_row(caps: &Capabilities, now: &PasteNow) -> CheckRow {
    let comp = compositor(caps);
    let desktop = match comp {
        Some(Compositor::Gnome) => "GNOME",
        Some(Compositor::Kde) => "KDE",
        _ => "Your desktop",
    };
    let Some(&first) = caps.inject.first() else {
        let (why, fix) = match caps.session {
            Session::MacOs => (NO_PASTE, accessibility_fix()),
            _ if now.rule => (
                "Pasting is set up but not switched on yet, so VoiceFlow copies the text and you paste it.",
                Fix::Command {
                    label: "Log out and back in once. If that doesn't help, run this and start VoiceFlow again".into(),
                    cmd: UINPUT_WAKE.into(),
                    needs_root: true,
                },
            ),
            _ => (
                NO_PASTE,
                Fix::Command {
                    label: "Install VoiceFlow's deb or rpm, or run this and start VoiceFlow again. Every app you run can then press keys"
                        .into(),
                    cmd: UINPUT_RULE.into(),
                    needs_root: true,
                },
            ),
        };
        return row("paste", None, CheckState::Missing, why, Some(fix));
    };
    let asks = caps.inject.contains(&InjectMethod::RemoteDesktop);
    if !now.works && asks {
        return row(
            "paste",
            name(InjectMethod::RemoteDesktop),
            CheckState::Missing,
            format!(
                "{desktop} has to agree once before VoiceFlow can paste. Until then it copies the text and you paste it."
            ),
            Some(Fix::Allow { label: "Allow pasting".into() }),
        );
    }
    if !now.works {
        return row(
            "paste",
            name(first),
            CheckState::Degraded,
            "Your keyboard layouts have the V key in different places, and VoiceFlow can't tell which one is on. So it copies the text and you paste it.",
            None,
        );
    }
    let gnome = "In an app GNOME can't name, such as a browser, the text also stays on the clipboard.";
    let (state, why) = match (first, comp) {
        (InjectMethod::Uinput, Some(Compositor::Gnome)) => (CheckState::Ok, format!("Works. {gnome}")),
        (InjectMethod::RemoteDesktop, Some(Compositor::Gnome)) => {
            (CheckState::Ok, format!("Works. GNOME shows its sharing sign for a while after each paste. {gnome}"))
        }
        (InjectMethod::RemoteDesktop, _) => {
            (CheckState::Ok, format!("Works. {desktop} may show a message when VoiceFlow pastes."))
        }
        (InjectMethod::WtypeBin, _) => (CheckState::Degraded, "Works, with the help of a program called wtype.".into()),
        _ => (CheckState::Ok, "Works.".into()),
    };
    row("paste", name(first), state, why, None)
}

const NO_PASTE: &str = "VoiceFlow can't press the paste keys here, so it copies the text and you paste it.";

fn clipboard_row(caps: &Capabilities) -> CheckRow {
    let wayland = compositor(caps).is_some();
    let Some(&method) = caps.clipboard.first() else {
        return row(
            "clipboard",
            None,
            CheckState::Missing,
            "VoiceFlow can't copy text on this desktop.",
            Some(Fix::Link {
                label: "Install wl-clipboard (provides wl-copy)".into(),
                url: "https://github.com/bugaevc/wl-clipboard".into(),
            }),
        );
    };
    let (state, why) = match method {
        ClipboardMethod::DataControl => (CheckState::Ok, "Works."),
        ClipboardMethod::X11 if wayland => (CheckState::Degraded, "Works, by an older route that a few apps may miss."),
        ClipboardMethod::WlCopyBin => (CheckState::Degraded, "Works, with the help of a program called wl-copy."),
        _ => (CheckState::Ok, "Works."),
    };
    row("clipboard", name(method), state, why, None)
}

fn overlay_row(caps: &Capabilities, settings: &Settings) -> CheckRow {
    if !settings.ui.overlay {
        return row("overlay", name(caps.overlay), CheckState::Ok, "You turned it off in Settings.", None);
    }
    let wayland = compositor(caps).is_some();
    let (state, why, fix) = match caps.overlay {
        OverlayMethod::None => {
            let fix = if compositor(caps) == Some(&Compositor::Gnome) {
                Fix::Link {
                    label: "About this limit in GNOME".into(),
                    url: "https://wayland.app/protocols/wlr-layer-shell-unstable-v1".into(),
                }
            } else {
                Fix::Link {
                    label: "About what the pill needs".into(),
                    url: "https://github.com/wmww/gtk-layer-shell".into(),
                }
            };
            (
                CheckState::Missing,
                "This desktop can't show the pill on top of other windows. Dictation works without it.",
                Some(fix),
            )
        }
        OverlayMethod::X11OverrideRedirect if wayland => {
            (CheckState::Degraded, "Works, but it may end up behind other windows.", None)
        }
        OverlayMethod::LayerShell => (CheckState::Ok, "Works. It never takes clicks or typing from other apps.", None),
        _ => (CheckState::Ok, "Works. It never takes clicks or typing from other apps.", None),
    };
    row("overlay", name(caps.overlay), state, why, fix)
}

fn tray_row(caps: &Capabilities) -> CheckRow {
    if caps.tray {
        let method = match caps.session {
            Session::MacOs => "MenuBar",
            Session::Windows => "NotificationArea",
            _ => "StatusNotifierItem",
        };
        return row("tray", Some(method.into()), CheckState::Ok, "Works.", None);
    }
    let fix = match (&caps.session, compositor(caps)) {
        (_, Some(Compositor::Gnome)) => Fix::Link {
            label: "Add a tray to GNOME (AppIndicator extension)".into(),
            url: "https://extensions.gnome.org/extension/615/appindicator-support/".into(),
        },
        (Session::X11 { .. }, _) => Fix::Link {
            label: "If you have a tray and the icon is missing, run snixembed".into(),
            url: "https://git.sr.ht/~steef/snixembed".into(),
        },
        _ => Fix::Snippet {
            label: "Use a bar with a tray. In waybar, add this".into(),
            text: "\"modules-right\": [\"tray\"]".into(),
        },
    };
    row("tray", None, CheckState::Missing, "This desktop has no tray, so there is no VoiceFlow icon.", Some(fix))
}

fn loopback_row(caps: &Capabilities) -> CheckRow {
    if caps.loopback {
        return row("loopback", None, CheckState::Ok, "Works. Meetings can record what the computer plays.", None);
    }
    let fix = match caps.session {
        Session::MacOs => Fix::OpenSettings {
            label: "In Privacy & Security, open Screen & System Audio Recording and turn VoiceFlow on.".into(),
            pane: "Privacy_ScreenCapture".into(),
        },
        _ => Fix::Link {
            label: "Install PipeWire, with pipewire-pulse".into(),
            url: "https://docs.pipewire.org/page_overview.html".into(),
        },
    };
    row("loopback", None, CheckState::Missing, "Not available. Meetings only have your microphone.", Some(fix))
}
