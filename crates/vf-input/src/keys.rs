use handy_keys::{Hotkey, Key as HKey, Modifiers};
use vf_core::{Chord, Key, NamedKey};

/// The handy-keys pattern a chord matches: compound modifiers (either side) plus at most one key.
pub fn to_hotkey(chord: &Chord) -> Option<Hotkey> {
    let mut mods = Modifiers::empty();
    let mut key = None;
    for k in &chord.0 {
        match k {
            Key::Ctrl => mods |= Modifiers::CTRL,
            Key::Shift => mods |= Modifiers::SHIFT,
            Key::Alt => mods |= Modifiers::OPT,
            Key::Super => mods |= Modifiers::CMD,
            Key::Fn => mods |= Modifiers::FN,
            Key::Named(NamedKey::RightCtrl) => mods |= Modifiers::CTRL_RIGHT,
            Key::Named(NamedKey::RightAlt) => mods |= Modifiers::OPT_RIGHT,
            other => key = Some(to_handy_key(*other)?),
        }
    }
    Hotkey::new(mods, key).ok()
}

pub(crate) const F_KEYS: [HKey; 24] = [
    HKey::F1,
    HKey::F2,
    HKey::F3,
    HKey::F4,
    HKey::F5,
    HKey::F6,
    HKey::F7,
    HKey::F8,
    HKey::F9,
    HKey::F10,
    HKey::F11,
    HKey::F12,
    HKey::F13,
    HKey::F14,
    HKey::F15,
    HKey::F16,
    HKey::F17,
    HKey::F18,
    HKey::F19,
    HKey::F20,
    HKey::F21,
    HKey::F22,
    HKey::F23,
    HKey::F24,
];
pub(crate) const LETTERS: [HKey; 26] = [
    HKey::A,
    HKey::B,
    HKey::C,
    HKey::D,
    HKey::E,
    HKey::F,
    HKey::G,
    HKey::H,
    HKey::I,
    HKey::J,
    HKey::K,
    HKey::L,
    HKey::M,
    HKey::N,
    HKey::O,
    HKey::P,
    HKey::Q,
    HKey::R,
    HKey::S,
    HKey::T,
    HKey::U,
    HKey::V,
    HKey::W,
    HKey::X,
    HKey::Y,
    HKey::Z,
];
pub(crate) const DIGITS: [HKey; 10] = [
    HKey::Num0,
    HKey::Num1,
    HKey::Num2,
    HKey::Num3,
    HKey::Num4,
    HKey::Num5,
    HKey::Num6,
    HKey::Num7,
    HKey::Num8,
    HKey::Num9,
];

fn to_handy_key(k: Key) -> Option<HKey> {
    Some(match k {
        Key::F(n @ 1..=24) => F_KEYS[usize::from(n - 1)],
        Key::Char(c @ 'a'..='z') => LETTERS[(c as u8 - b'a') as usize],
        Key::Char(c @ '0'..='9') => DIGITS[(c as u8 - b'0') as usize],
        Key::Char('-') => HKey::Minus,
        Key::Char('=') => HKey::Equal,
        Key::Char('[') => HKey::LeftBracket,
        Key::Char(']') => HKey::RightBracket,
        Key::Char('\\') => HKey::Backslash,
        Key::Char(';') => HKey::Semicolon,
        Key::Char('\'') => HKey::Quote,
        Key::Char(',') => HKey::Comma,
        Key::Char('.') => HKey::Period,
        Key::Char('/') => HKey::Slash,
        Key::Char('`') => HKey::Grave,
        Key::Named(NamedKey::Space) => HKey::Space,
        Key::Named(NamedKey::Insert) => HKey::Insert,
        Key::Named(NamedKey::Pause) => HKey::Pause,
        Key::Named(NamedKey::ScrollLock) => HKey::ScrollLock,
        Key::Named(NamedKey::CapsLock) => HKey::CapsLock,
        Key::Named(NamedKey::Escape) => HKey::Escape,
        Key::Named(NamedKey::Enter) => HKey::Return,
        Key::Named(NamedKey::Tab) => HKey::Tab,
        _ => return None,
    })
}

/// XKB keysym name of a non-modifier key, as compositors spell it in bind lines.
pub fn keysym_name(k: Key) -> Option<String> {
    let s = match k {
        Key::F(n) => return Some(format!("F{n}")),
        Key::Char(c) if c.is_ascii_alphanumeric() => return Some(c.to_ascii_lowercase().to_string()),
        Key::Char('-') => "minus",
        Key::Char('=') => "equal",
        Key::Char('+') => "plus",
        Key::Char('[') => "bracketleft",
        Key::Char(']') => "bracketright",
        Key::Char('\\') => "backslash",
        Key::Char(';') => "semicolon",
        Key::Char('\'') => "apostrophe",
        Key::Char(',') => "comma",
        Key::Char('.') => "period",
        Key::Char('/') => "slash",
        Key::Char('`') => "grave",
        Key::Named(NamedKey::Space) => "space",
        Key::Named(NamedKey::Insert) => "Insert",
        Key::Named(NamedKey::Pause) => "Pause",
        Key::Named(NamedKey::ScrollLock) => "Scroll_Lock",
        Key::Named(NamedKey::CapsLock) => "Caps_Lock",
        Key::Named(NamedKey::RightCtrl) => "Control_R",
        Key::Named(NamedKey::RightAlt) => "Alt_R",
        Key::Named(NamedKey::Escape) => "Escape",
        Key::Named(NamedKey::Enter) => "Return",
        Key::Named(NamedKey::Tab) => "Tab",
        _ => return None,
    };
    Some(s.to_string())
}

/// Left-hand keysym of a modifier, used as the trigger key of a modifier-only bind.
pub fn modifier_keysym(k: Key) -> Option<&'static str> {
    Some(match k {
        Key::Ctrl => "Control_L",
        Key::Shift => "Shift_L",
        Key::Alt => "Alt_L",
        Key::Super => "Super_L",
        _ => return None,
    })
}

/// XKB keysym number of a non-modifier key. Latin-1 keysyms equal their character code.
#[cfg(target_os = "linux")]
pub fn keysym(k: Key) -> Option<u32> {
    Some(match k {
        Key::F(n @ 1..=24) => 0xffbd + u32::from(n),
        Key::Char(c) if c.is_ascii_graphic() => c.to_ascii_lowercase() as u32,
        Key::Named(n) => match n {
            NamedKey::Space => 0x20,
            NamedKey::Insert => 0xff63,
            NamedKey::Pause => 0xff13,
            NamedKey::ScrollLock => 0xff14,
            NamedKey::CapsLock => 0xffe5,
            NamedKey::RightCtrl => 0xffe4,
            NamedKey::RightAlt => 0xffea,
            NamedKey::Escape => 0xff1b,
            NamedKey::Enter => 0xff0d,
            NamedKey::Tab => 0xff09,
        },
        _ => return None,
    })
}

/// The number of [`modifier_keysym`].
#[cfg(target_os = "linux")]
pub fn modifier_keysym_code(k: Key) -> Option<u32> {
    Some(match k {
        Key::Ctrl => 0xffe3,
        Key::Shift => 0xffe1,
        Key::Alt => 0xffe9,
        Key::Super => 0xffeb,
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hk(s: &str) -> Option<String> {
        to_hotkey(&s.parse::<Chord>().unwrap()).map(|h| h.to_string())
    }

    #[test]
    fn thirty_chords_parse_and_map() {
        let cases: [(&str, &str, Option<&str>); 30] = [
            ("ctrl+super", "Ctrl+Super", Some("Ctrl+Cmd")),
            ("Super+Ctrl", "Ctrl+Super", Some("Ctrl+Cmd")),
            ("win+control", "Ctrl+Super", Some("Ctrl+Cmd")),
            ("cmd+shift+a", "Shift+Super+A", Some("Shift+Cmd+A")),
            ("Alt+Space", "Alt+Space", Some("Opt+Space")),
            ("option+space", "Alt+Space", Some("Opt+Space")),
            ("F9", "F9", Some("F9")),
            ("f13", "F13", Some("F13")),
            ("F24", "F24", Some("F24")),
            ("shift+F12", "Shift+F12", Some("Shift+F12")),
            ("ctrl+shift+f12", "Ctrl+Shift+F12", Some("Ctrl+Shift+F12")),
            ("Pause", "Pause", Some("Pause")),
            ("ScrollLock", "ScrollLock", Some("ScrollLock")),
            ("scroll_lock", "ScrollLock", Some("ScrollLock")),
            ("Insert", "Insert", Some("Insert")),
            ("caps", "CapsLock", Some("CapsLock")),
            ("RightAlt", "RightAlt", Some("OptRight")),
            ("altgr", "RightAlt", Some("OptRight")),
            ("rctrl", "RightCtrl", Some("CtrlRight")),
            ("super+escape", "Super+Escape", Some("Cmd+Escape")),
            ("ctrl+enter", "Ctrl+Enter", Some("Ctrl+Return")),
            ("alt+tab", "Alt+Tab", Some("Opt+Tab")),
            ("super+h", "Super+H", Some("Cmd+H")),
            ("ctrl+alt+1", "Ctrl+Alt+1", Some("Ctrl+Opt+1")),
            ("super+period", "Super+.", None),
            ("super+.", "Super+.", Some("Cmd+.")),
            ("ctrl+/", "Ctrl+/", Some("Ctrl+/")),
            ("Ctrl++", "Ctrl++", None),
            ("fn", "Fn", Some("Fn")),
            (" ctrl + super ", "Ctrl+Super", Some("Ctrl+Cmd")),
        ];
        for (input, display, handy) in cases {
            let parsed = input.parse::<Chord>();
            if input == "super+period" {
                assert!(parsed.is_err(), "{input}");
                continue;
            }
            let chord = parsed.unwrap_or_else(|e| panic!("{input}: {e}"));
            assert_eq!(chord.to_string(), display, "{input}");
            assert_eq!(hk(input).as_deref(), handy, "{input}");
        }
    }

    #[test]
    fn keysyms() {
        assert_eq!(keysym_name(Key::Char('a')).as_deref(), Some("a"));
        assert_eq!(keysym_name(Key::Named(NamedKey::Enter)).as_deref(), Some("Return"));
        assert_eq!(keysym_name(Key::Fn), None);
        assert_eq!(modifier_keysym(Key::Super), Some("Super_L"));
    }
}
