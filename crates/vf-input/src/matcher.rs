use crate::{Action, HotkeyEvent, bindings_of};
use handy_keys::{Hotkey, Key, Modifiers};
use std::collections::HashSet;
use vf_core::{Chord, Hotkeys};

/// Turns a raw key stream (modifier state plus the key that changed) into press/release edges
/// per bound action.
#[derive(Debug)]
pub struct Matcher {
    bound: Vec<(Action, Hotkey, Chord)>,
    pressed: HashSet<Action>,
    /// Kept by a source whose events don't carry the modifiers (X11).
    #[cfg_attr(not(target_os = "linux"), allow(dead_code, reason = "only the X11 backend reads it"))]
    pub mods: Modifiers,
}

impl Matcher {
    pub fn new(bindings: &Hotkeys) -> Self {
        let bound = bindings_of(bindings)
            .filter_map(|(a, c)| match crate::keys::to_hotkey(c) {
                Some(h) => Some((a, h, c.clone())),
                None => {
                    log::warn!("hotkey {c} has no key this backend can watch; skipped");
                    None
                }
            })
            .collect();
        Matcher { bound, pressed: HashSet::new(), mods: Modifiers::empty() }
    }

    /// Replaces the bindings and releases anything held under the old ones.
    pub fn rebind(&mut self, bindings: &Hotkeys) -> Vec<HotkeyEvent> {
        let out = Action::ALL.into_iter().filter(|a| self.pressed.contains(a)).map(HotkeyEvent::Released).collect();
        self.pressed.clear();
        self.bound = Matcher::new(bindings).bound;
        out
    }

    pub fn triggers(&self) -> Vec<(Action, String)> {
        self.bound.iter().map(|(a, _, c)| (*a, c.to_string())).collect()
    }

    pub fn chord(&self, action: Action) -> Option<Chord> {
        self.bound.iter().find(|(a, ..)| *a == action).map(|(_, _, c)| c.clone())
    }

    /// The release of `action` was lost, and maybe that of a modifier too: `mods` is what is really down.
    pub fn forget(&mut self, action: Action, mods: Option<Modifiers>) {
        self.pressed.remove(&action);
        if let Some(mods) = mods {
            self.mods = mods;
        }
    }

    pub fn feed(&mut self, modifiers: Modifiers, key: Option<Key>, down: bool) -> Vec<HotkeyEvent> {
        let mut out = Vec::new();
        for (action, hk, _) in &self.bound {
            let held = self.pressed.contains(action);
            if down && !held && hk.modifiers.matches(modifiers) && hk.key == key {
                self.pressed.insert(*action);
                out.push(HotkeyEvent::Pressed(*action));
            } else if !down
                && held
                && ((key.is_some() && hk.key == key) || (key.is_none() && !hk.modifiers.matches(modifiers)))
            {
                self.pressed.remove(action);
                out.push(HotkeyEvent::Released(*action));
            }
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use HotkeyEvent::{Pressed, Released};
    use vf_core::MethodPref;

    fn bindings(hold: &str, toggle: &str) -> Hotkeys {
        Hotkeys {
            hold: Some(hold.parse().unwrap()),
            toggle: Some(toggle.parse().unwrap()),
            fix_last: None,
            paste_last: None,
            language_hold: None,
            method: MethodPref::Auto,
        }
    }

    #[test]
    fn modifier_only_hold_presses_and_releases() {
        let mut m = Matcher::new(&bindings("Ctrl+Super", "F9"));
        assert!(m.feed(Modifiers::CTRL_LEFT, None, true).is_empty());
        assert_eq!(m.feed(Modifiers::CTRL_LEFT | Modifiers::CMD_LEFT, None, true), [Pressed(Action::Hold)]);
        assert!(m.feed(Modifiers::CTRL_LEFT | Modifiers::CMD_LEFT, None, true).is_empty(), "repeat");
        assert_eq!(m.feed(Modifiers::CMD_LEFT, None, false), [Released(Action::Hold)]);
        assert!(m.feed(Modifiers::empty(), None, false).is_empty());
    }

    #[test]
    fn extra_modifier_does_not_match() {
        let mut m = Matcher::new(&bindings("Ctrl+Super", "F9"));
        assert!(m.feed(Modifiers::CTRL_LEFT | Modifiers::CMD_LEFT | Modifiers::SHIFT_LEFT, None, true).is_empty());
    }

    #[test]
    fn key_chord_releases_on_key_up() {
        let mut m = Matcher::new(&bindings("Ctrl+Super", "F9"));
        assert_eq!(m.feed(Modifiers::empty(), Some(Key::F9), true), [Pressed(Action::Toggle)]);
        assert_eq!(m.feed(Modifiers::empty(), Some(Key::F9), false), [Released(Action::Toggle)]);
    }

    #[test]
    fn the_press_after_a_lost_release_is_heard() {
        let mut m = Matcher::new(&bindings("Ctrl+Super", "F9"));
        m.mods = Modifiers::CTRL_LEFT | Modifiers::CMD_LEFT;
        assert_eq!(m.feed(m.mods, None, true), [Pressed(Action::Hold)]);
        assert!(m.feed(m.mods, None, true).is_empty(), "still pressed as far as it knows");
        m.forget(Action::Hold, Some(Modifiers::empty()));
        assert_eq!(m.mods, Modifiers::empty());
        assert_eq!(m.feed(Modifiers::CTRL_LEFT | Modifiers::CMD_LEFT, None, true), [Pressed(Action::Hold)]);
    }

    #[test]
    fn rebind_releases_held() {
        let mut m = Matcher::new(&bindings("Ctrl+Super", "F9"));
        m.feed(Modifiers::empty(), Some(Key::F9), true);
        assert_eq!(m.rebind(&bindings("Alt+Space", "F10")), [Released(Action::Toggle)]);
        assert!(m.feed(Modifiers::empty(), Some(Key::F9), true).is_empty());
    }
}
