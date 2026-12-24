use crate::{Action, KeyEdge};
use std::collections::HashMap;
use std::sync::{Mutex, MutexGuard};
use std::time::{Duration, Instant};

/// After the first key of a chord comes up, the others may stay down this long.
const HAND_OFF: Duration = Duration::from_millis(150);
/// How long a press may last when nothing will report its end.
const BLIND_PRESS: Duration = Duration::from_millis(600);

/// Whether a hand may still be on a hotkey. A paste sent then would mix with the held modifiers, and the target would
/// get an escape code instead of the text.
#[derive(Debug, Default)]
pub struct Hands(Mutex<State>);

#[derive(Debug, Default)]
struct State {
    down: HashMap<Action, Press>,
    last_up: Option<Instant>,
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

    pub fn edge(&self, edge: &KeyEdge, now: Instant) {
        let mut s = self.state();
        match edge {
            KeyEdge::Down(a) => {
                let lost_the_last_one = s.down.contains_key(a);
                s.down.insert(*a, Press { at: now, will_release: a.is_held() && !lost_the_last_one });
            }
            KeyEdge::Up { action, .. } => {
                s.down.remove(action);
                s.last_up = Some(now);
            }
        }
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
            hands.edge(e, t(*ms));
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
}
