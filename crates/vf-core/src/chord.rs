use serde::{Deserialize, Serialize};
use std::fmt;
use std::str::FromStr;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize, specta::Type)]
pub enum NamedKey {
    Space,
    Insert,
    Pause,
    ScrollLock,
    CapsLock,
    RightCtrl,
    RightAlt,
    Escape,
    Enter,
    Tab,
}

/// Modifiers come first in declaration order, so the derived `Ord` sorts a chord
/// into its normalized form.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize, specta::Type)]
pub enum Key {
    Ctrl,
    Shift,
    Alt,
    Super,
    Fn,
    F(u8),
    Char(char),
    Named(NamedKey),
}

impl Key {
    pub fn is_modifier(self) -> bool {
        matches!(self, Key::Ctrl | Key::Shift | Key::Alt | Key::Super | Key::Fn)
    }
}

/// Normalized: modifiers sorted and deduplicated, then at most one non-modifier key.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize, specta::Type)]
pub struct Chord(pub Vec<Key>);

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ChordError {
    Empty,
    UnknownKey(String),
    TwoKeys,
}

impl fmt::Display for ChordError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ChordError::Empty => f.write_str("empty chord"),
            ChordError::UnknownKey(k) => write!(f, "unknown key '{k}'"),
            ChordError::TwoKeys => f.write_str("a chord holds at most one non-modifier key"),
        }
    }
}

impl std::error::Error for ChordError {}

impl Chord {
    pub fn new(keys: Vec<Key>) -> Result<Chord, ChordError> {
        Chord(keys).normalize()
    }

    pub fn normalize(self) -> Result<Chord, ChordError> {
        let mut keys = self.0;
        for k in &mut keys {
            if let Key::Char(c) = k {
                *c = c.to_ascii_lowercase();
            }
        }
        keys.sort();
        keys.dedup();
        if keys.is_empty() {
            return Err(ChordError::Empty);
        }
        if keys.iter().filter(|k| !k.is_modifier()).count() > 1 {
            return Err(ChordError::TwoKeys);
        }
        Ok(Chord(keys))
    }

    pub fn modifiers(&self) -> impl Iterator<Item = Key> + '_ {
        self.0.iter().copied().filter(|k| k.is_modifier())
    }

    pub fn key(&self) -> Option<Key> {
        self.0.iter().copied().find(|k| !k.is_modifier())
    }
}

fn parse_key(token: &str) -> Result<Key, ChordError> {
    let lower = token.to_ascii_lowercase();
    let key = match lower.as_str() {
        "ctrl" | "control" | "ctl" => Key::Ctrl,
        "shift" => Key::Shift,
        "alt" | "option" | "opt" => Key::Alt,
        "super" | "meta" | "win" | "windows" | "cmd" | "command" | "logo" | "mod4" => Key::Super,
        "fn" => Key::Fn,
        "space" => Key::Named(NamedKey::Space),
        "insert" | "ins" => Key::Named(NamedKey::Insert),
        "pause" => Key::Named(NamedKey::Pause),
        "scrolllock" | "scroll_lock" => Key::Named(NamedKey::ScrollLock),
        "capslock" | "caps_lock" | "caps" => Key::Named(NamedKey::CapsLock),
        "rightctrl" | "rctrl" | "right_ctrl" | "control_r" => Key::Named(NamedKey::RightCtrl),
        "rightalt" | "ralt" | "right_alt" | "altgr" | "alt_r" => Key::Named(NamedKey::RightAlt),
        "escape" | "esc" => Key::Named(NamedKey::Escape),
        "enter" | "return" => Key::Named(NamedKey::Enter),
        "tab" => Key::Named(NamedKey::Tab),
        _ => {
            if let Some(n) = lower.strip_prefix('f').and_then(|n| n.parse::<u8>().ok())
                && (1..=24).contains(&n)
            {
                return Ok(Key::F(n));
            }
            let mut chars = token.chars();
            match (chars.next(), chars.next()) {
                (Some(c), None) if !c.is_whitespace() && c != '+' => Key::Char(c.to_ascii_lowercase()),
                _ => return Err(ChordError::UnknownKey(token.to_string())),
            }
        }
    };
    Ok(key)
}

impl FromStr for Chord {
    type Err = ChordError;

    fn from_str(s: &str) -> Result<Chord, ChordError> {
        let s = s.trim();
        if s.is_empty() {
            return Err(ChordError::Empty);
        }
        // "+" on its own or as the last token is the plus key ("Ctrl++").
        let mut tokens: Vec<&str> = Vec::new();
        let mut rest = s;
        while !rest.is_empty() {
            match rest.find('+') {
                Some(0) => {
                    tokens.push("+");
                    rest = rest[1..].strip_prefix('+').unwrap_or(&rest[1..]);
                }
                Some(i) => {
                    tokens.push(&rest[..i]);
                    rest = &rest[i + 1..];
                }
                None => {
                    tokens.push(rest);
                    rest = "";
                }
            }
        }
        let keys = tokens
            .into_iter()
            .map(|t| t.trim())
            .filter(|t| !t.is_empty())
            .map(|t| if t == "+" { Ok(Key::Char('+')) } else { parse_key(t) })
            .collect::<Result<Vec<_>, _>>()?;
        Chord::new(keys)
    }
}

impl fmt::Display for Key {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Key::Ctrl => f.write_str("Ctrl"),
            Key::Shift => f.write_str("Shift"),
            Key::Alt => f.write_str("Alt"),
            Key::Super => f.write_str("Super"),
            Key::Fn => f.write_str("Fn"),
            Key::F(n) => write!(f, "F{n}"),
            Key::Char(c) => write!(f, "{}", c.to_ascii_uppercase()),
            Key::Named(n) => write!(f, "{n:?}"),
        }
    }
}

impl fmt::Display for Chord {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        for (i, k) in self.0.iter().enumerate() {
            if i > 0 {
                f.write_str("+")?;
            }
            write!(f, "{k}")?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn c(s: &str) -> Chord {
        s.parse().unwrap()
    }

    #[test]
    fn parses_and_normalizes() {
        assert_eq!(c("super+ctrl"), Chord(vec![Key::Ctrl, Key::Super]));
        assert_eq!(c("Ctrl+Super").to_string(), "Ctrl+Super");
        assert_eq!(c("shift+ctrl+space").to_string(), "Ctrl+Shift+Space");
        assert_eq!(c("Cmd+Shift+a").to_string(), "Shift+Super+A");
        assert_eq!(c("F13"), Chord(vec![Key::F(13)]));
        assert_eq!(c("RightAlt"), Chord(vec![Key::Named(NamedKey::RightAlt)]));
        assert_eq!(c("ctrl+ctrl+x"), c("Ctrl+X"));
        assert_eq!(c("Ctrl++"), Chord(vec![Key::Ctrl, Key::Char('+')]));
    }

    #[test]
    fn display_round_trips() {
        for s in ["Ctrl+Super", "Alt+Space", "Ctrl+Shift+F12", "Fn", "Super+Escape", "Ctrl++"] {
            assert_eq!(c(&c(s).to_string()), c(s), "{s}");
        }
    }

    #[test]
    fn rejects_bad_chords() {
        assert_eq!("".parse::<Chord>(), Err(ChordError::Empty));
        assert_eq!("ctrl+a+b".parse::<Chord>(), Err(ChordError::TwoKeys));
        assert!(matches!("ctrl+banana".parse::<Chord>(), Err(ChordError::UnknownKey(_))));
        assert!(matches!("F25".parse::<Chord>(), Err(ChordError::UnknownKey(_))));
    }
}
