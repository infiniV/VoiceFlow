use crate::{Action, KeyEdge};
use std::collections::{HashMap, HashSet};
use std::sync::{Mutex, MutexGuard};
use std::time::{Duration, Instant};
use vf_core::PasteChord;

/// After the first key of a chord comes up, the others may stay down this long.
const HAND_OFF: Duration = Duration::from_millis(150);
/// How long a press may last when nothing will report its end.
const BLIND_PRESS: Duration = Duration::from_millis(600);
/// How long after the app's own paste keys came up a desktop may still report them.
const ECHO: Duration = Duration::from_millis(150);

/// Whether a hand may still be on a hotkey. A paste sent then would mix with the held modifiers, and the target would
/// get an escape code instead of the text.
#[derive(Debug, Default)]
pub struct Hands(Mutex<State>);

#[derive(Debug, Default)]
struct State {
    down: HashMap<Action, Press>,
    last_up: Option<Instant>,
    /// The paste keys the app pressed last, and when they came up. `None`: they are down.
    ours: Option<(PasteChord, Option<Instant>)>,
    /// Presses that were the app's own; their releases are too.
    echoes: HashSet<Action>,
}

/// Whether a hotkey, as the settings or the desktop spell it, is made of nothing but the keys of `paste`. Only then can
/// the paste have pressed it.
fn made_of(trigger: &str, paste: PasteChord) -> bool {
    const CTRL: &[&str] = &["ctrl", "control"];
    const SHIFT: &[&str] = &["shift"];
    const V: &[&str] = &["v"];
    const INSERT: &[&str] = &["insert", "ins"];
    const CMD: &[&str] = &["super", "cmd", "command", "meta"];
    let keys: &[&[&str]] = match paste {
        PasteChord::CtrlShiftV => &[CTRL, SHIFT, V],
        PasteChord::ShiftInsert => &[SHIFT, INSERT],
        PasteChord::CmdV | PasteChord::Auto if cfg!(target_os = "macos") => &[CMD, V],
        PasteChord::CtrlV | PasteChord::CmdV | PasteChord::Auto => &[CTRL, V],
    };
    let trigger = trigger.to_lowercase();
    // GNOME says "Press <Control><Shift>v".
    let mut words = trigger.split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty() && *w != "press").peekable();
    words.peek().is_some() && words.all(|w| keys.iter().any(|k| k.contains(&w)))
}

#[derive(Debug, Clone, Copy)]
struct Press {
    at: Instant,
    /// False when the source has shown it loses this key's release, or never binds one.
    will_release: bool,
}

impl Hands {
    fn state(&self) -> MutexGuard<'_, State> {
        self.0.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// The app presses the keys of a paste now, or with `None` has let go of them.
    pub fn pasting(&self, chord: Option<PasteChord>, now: Instant) {
        let mut s = self.state();
        s.ours = match chord {
            Some(chord) => Some((chord, None)),
            None => s.ours.map(|(chord, _)| (chord, Some(now))),
        };
    }

    /// Takes note of an edge. False when no hand made it: a desktop can't tell the app's own paste keys from the
    /// keyboard's, and reports them where the hotkey is made of the same keys. `trigger` is that hotkey.
    #[must_use]
    pub fn edge(&self, edge: &KeyEdge, trigger: impl FnOnce() -> String, now: Instant) -> bool {
        let mut s = self.state();
        match edge {
            KeyEdge::Down(a) => {
                let ours = s.ours.filter(|(_, up)| up.is_none_or(|t| now.saturating_duration_since(t) < ECHO));
                if ours.is_some_and(|(chord, _)| made_of(&trigger(), chord)) {
                    s.echoes.insert(*a);
                    return false;
                }
                s.echoes.remove(a);
                let lost_the_last_one = s.down.contains_key(a);
                s.down.insert(*a, Press { at: now, will_release: a.is_held() && !lost_the_last_one });
            }
            KeyEdge::Up { action, .. } => {
                if s.echoes.remove(action) {
                    return false;
                }
                s.down.remove(action);
                s.last_up = Some(now);
            }
        }
        true
    }

    /// A stop that came from a key we never saw, such as a compositor bind running `voiceflow ptt stop`.
    pub fn unseen_key(&self, now: Instant) {
        self.state().last_up = Some(now);
    }

    pub fn on_keys(&self, now: Instant) -> bool {
        let s = self.state();
        s.last_up.is_some_and(|t| now.saturating_duration_since(t) < HAND_OFF)
            || s.down.values().any(|p| p.will_release || now.saturating_duration_since(p.at) < BLIND_PRESS)
    }
}

/// Runs what a source reported while the app pressed the keys of `paste` through the watchdog and [`Hands`]. Returns how
/// many edges there were and how many were taken for a hand's, then the same for a press by hand right after.
#[cfg(test)]
pub(crate) fn echo(
    reported: &[crate::HotkeyEvent],
    trigger: &str,
    paste: PasteChord,
    repeat_gap: Option<Duration>,
) -> [(usize, usize); 2] {
    let (hands, t0) = (Hands::default(), Instant::now());
    let run = |events: &[crate::HotkeyEvent], from: Duration| {
        let mut watchdog = crate::Watchdog::new(repeat_gap);
        let (mut all, mut by_hand) = (0, 0);
        for (i, ev) in (0u32..).zip(events) {
            let at = from + Duration::from_millis(5) * i;
            for edge in watchdog.event(*ev, at) {
                all += 1;
                by_hand += usize::from(hands.edge(&edge, || trigger.into(), t0 + at));
            }
        }
        (all, by_hand)
    };
    hands.pasting(Some(paste), t0);
    let own = run(reported, Duration::ZERO);
    hands.pasting(None, t0);
    assert!(
        !hands.on_keys(t0 + Duration::from_millis(1)),
        "the next part of a long text would wait for the app itself"
    );
    [own, run(reported, ECHO)]
}

#[cfg(test)]
mod tests {
    use super::*;

    const DOWN: KeyEdge = KeyEdge::Down(Action::Hold);
    const UP: KeyEdge = KeyEdge::Up { action: Action::Hold, held: Duration::ZERO };

    /// `edges` at their times, then whether hands are on the keys at each probe time.
    fn probe(edges: &[(u64, KeyEdge)], at: &[(u64, bool)]) {
        let t0 = Instant::now();
        let t = |ms: u64| t0 + Duration::from_millis(ms);
        let hands = Hands::default();
        for (ms, e) in edges {
            assert!(hands.edge(e, || "F9".into(), t(*ms)));
        }
        for (ms, want) in at {
            assert_eq!(hands.on_keys(t(*ms)), *want, "{edges:?} at {ms} ms");
        }
    }

    #[test]
    fn waits_for_the_release_however_late_it_is_then_for_the_other_keys_of_the_chord() {
        probe(&[], &[(0, false)]);
        probe(&[(0, DOWN)], &[(1, true), (1900, true)]);
        probe(&[(0, DOWN), (400, UP)], &[(401, true), (549, true), (550, false)]);
    }

    #[test]
    fn a_source_that_loses_releases_is_not_waited_on_for_long() {
        probe(&[(0, DOWN), (4000, DOWN)], &[(4401, true), (4599, true), (4600, false)]);
        probe(&[(0, KeyEdge::Down(Action::PasteLast))], &[(599, true), (600, false)]);
    }

    #[test]
    fn a_source_that_reports_again_is_trusted_again() {
        probe(&[(0, DOWN), (4000, DOWN), (4100, UP), (9000, DOWN)], &[(9900, true)]);
    }

    #[test]
    fn an_unseen_key_gets_the_hand_off() {
        let (hands, t) = (Hands::default(), Instant::now());
        hands.unseen_key(t);
        assert!(hands.on_keys(t));
        assert!(!hands.on_keys(t + HAND_OFF));
    }

    #[test]
    fn a_hotkey_the_paste_cannot_press_is_always_a_hand() {
        use PasteChord::{CtrlShiftV, CtrlV, ShiftInsert};
        for (trigger, paste, ours) in [
            ("Ctrl+Shift", CtrlShiftV, true),
            ("Ctrl+Shift", CtrlV, false),
            ("Ctrl+Shift+V", CtrlShiftV, true),
            ("Press <Control><Shift>v", CtrlShiftV, true),
            ("Shift+Insert", ShiftInsert, true),
            ("Ctrl+Super", CtrlShiftV, false),
            ("Super+F9", CtrlShiftV, false),
            ("RightCtrl", CtrlV, false),
            ("", CtrlV, false),
        ] {
            assert_eq!(made_of(trigger, paste), ours, "{trigger:?} {paste:?}");
        }
        let (hands, t) = (Hands::default(), Instant::now());
        hands.pasting(Some(CtrlShiftV), t);
        assert!(hands.edge(&DOWN, || "Ctrl+Super".into(), t), "talking again while the last text lands");
        assert!(hands.on_keys(t));
    }

    /// GNOME's and KDE's portal say which shortcut was pressed and in their own words what its keys are.
    #[test]
    fn a_portal_that_reports_the_paste_keys_starts_nothing() {
        use crate::HotkeyEvent::{Pressed, Released};
        let events = [Pressed(Action::PasteLast), Released(Action::PasteLast)];
        for (trigger, gap) in [("Press <Control><Shift>v", Some(Duration::from_millis(550))), ("Ctrl+Shift+V", None)] {
            assert_eq!(echo(&events, trigger, PasteChord::CtrlShiftV, gap), [(2, 0), (2, 2)], "{trigger}");
        }
    }

    /// evdev, macOS and Windows: handy-keys gives the modifiers with every key.
    #[test]
    fn a_raw_listener_that_hears_the_paste_keys_starts_nothing() {
        use handy_keys::{Key, Modifiers};
        let hotkeys = vf_core::Hotkeys {
            hold: Some("Ctrl+Shift".parse().unwrap()),
            toggle: None,
            fix_last: None,
            paste_last: Some("Ctrl+Shift+V".parse().unwrap()),
            language_hold: None,
            method: vf_core::MethodPref::Auto,
        };
        let mut m = crate::matcher::Matcher::new(&hotkeys);
        let (ctrl, both) = (Modifiers::CTRL_LEFT, Modifiers::CTRL_LEFT | Modifiers::SHIFT_LEFT);
        let keys = [
            (ctrl, None, true),
            (both, None, true),
            (both, Some(Key::V), true),
            (both, Some(Key::V), false),
            (ctrl, None, false),
            (Modifiers::empty(), None, false),
        ];
        let events: Vec<_> = keys.into_iter().flat_map(|(mods, key, down)| m.feed(mods, key, down)).collect();
        assert_eq!(echo(&events, "Ctrl+Shift+V", PasteChord::CtrlShiftV, None), [(4, 0), (4, 4)]);
    }
}
