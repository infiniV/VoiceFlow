use crate::physical::UP_FOR;
use crate::{Action, HotkeyEvent, KeyEdge};
use std::collections::HashMap;
use std::time::Duration;

/// How long a press may outlive the physical release before the watchdog releases it (R10).
pub const STUCK_AFTER: Duration = Duration::from_secs(2);

/// Two presses closer than this are one press reported twice (Hyprland's `bind` + `bindr` on `global` both fire on it).
const DOUBLED: Duration = Duration::from_millis(100);

#[derive(Debug, Clone, Copy)]
struct Press {
    first: Duration,
    /// The last sign that the key was down: the press itself or its latest repeat.
    last: Duration,
    /// When the system last said the key was down, and since when it says it is up.
    seen_down: Option<Duration>,
    up_since: Option<Duration>,
}

impl Press {
    fn new(now: Duration) -> Press {
        Press { first: now, last: now, seen_down: None, up_since: None }
    }
}

/// Turns what a backend reports into clean key edges: no duplicate presses, no stray releases, and how long the key was
/// down. Time is a `Duration` from any fixed origin.
///
/// A backend that repeats presses while a key is held (GNOME's portal sends `Activated` every 30 ms) gives
/// `repeat_gap`: the key counts as up once presses stop for that long, and the watchdog reports it `STUCK_AFTER` past the
/// last press. A backend that never repeats passes `None`: a second press there means the release was lost, and it
/// passes through as a press, which is the user asking to stop.
#[derive(Debug)]
pub struct Watchdog {
    repeat_gap: Option<Duration>,
    held: HashMap<Action, Press>,
}

impl Watchdog {
    pub fn new(repeat_gap: Option<Duration>) -> Self {
        Watchdog { repeat_gap, held: HashMap::new() }
    }

    pub fn event(&mut self, ev: HotkeyEvent, now: Duration) -> Vec<KeyEdge> {
        match ev {
            HotkeyEvent::Pressed(a) => {
                let Some(p) = self.held.get_mut(&a) else {
                    self.held.insert(a, Press::new(now));
                    return vec![KeyEdge::Down(a)];
                };
                if now.saturating_sub(p.last) < self.repeat_gap.unwrap_or(DOUBLED) {
                    if self.repeat_gap.is_some() {
                        p.last = now;
                    }
                    return vec![];
                }
                let held = p.last - p.first;
                *p = Press::new(now);
                match self.repeat_gap {
                    Some(_) => vec![KeyEdge::Up { action: a, held }, KeyEdge::Down(a)],
                    None => vec![KeyEdge::Down(a)],
                }
            }
            HotkeyEvent::Released(a) => match self.held.remove(&a) {
                Some(p) => vec![KeyEdge::Up { action: a, held: now.saturating_sub(p.first) }],
                None => vec![],
            },
        }
    }

    pub fn tick(&mut self, now: Duration) -> Vec<KeyEdge> {
        if self.repeat_gap.is_none() {
            return vec![];
        }
        let stuck = |p: &Press| now >= p.last + STUCK_AFTER;
        Action::ALL
            .into_iter()
            .filter_map(|a| {
                let p = self.held.get(&a).copied().filter(stuck)?;
                self.held.remove(&a);
                Some(KeyEdge::Up { action: a, held: p.last - p.first })
            })
            .collect()
    }

    /// What the system says about a key that should be down (see `physical`). Up for `UP_FOR` means its release was lost.
    ///
    /// The system must have seen this very press as down first: one that never does can't see the key at all. The hold
    /// counts up to that last look, not to now, so a tap stays a tap however late the looks are.
    pub fn look(&mut self, a: Action, down: Option<bool>, now: Duration) -> Option<KeyEdge> {
        let p = self.held.get_mut(&a)?;
        match (down, p.seen_down) {
            (Some(true), _) => {
                p.seen_down = Some(now);
                p.up_since = None;
                None
            }
            (Some(false), Some(seen)) => {
                if now.saturating_sub(*p.up_since.get_or_insert(now)) < UP_FOR {
                    return None;
                }
                let held = seen.saturating_sub(p.first);
                self.held.remove(&a);
                Some(KeyEdge::Up { action: a, held })
            }
            _ => {
                p.up_since = None;
                None
            }
        }
    }

    pub fn held(&self) -> Vec<Action> {
        Action::ALL.into_iter().filter(|a| self.held.contains_key(a)).collect()
    }

    pub fn needs_tick(&self) -> bool {
        self.repeat_gap.is_some() && !self.held.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use HotkeyEvent::{Pressed, Released};

    const DOWN: KeyEdge = KeyEdge::Down(Action::Hold);

    fn ms(n: u64) -> Duration {
        Duration::from_millis(n)
    }

    fn up(held: u64) -> KeyEdge {
        KeyEdge::Up { action: Action::Hold, held: ms(held) }
    }

    #[test]
    fn a_clean_press_and_release_reports_how_long_it_was_held() {
        let mut w = Watchdog::new(None);
        assert_eq!(w.event(Pressed(Action::Hold), ms(100)), [DOWN]);
        assert_eq!(w.event(Released(Action::Hold), ms(1000)), [up(900)]);
        assert!(w.tick(ms(10_000)).is_empty());
    }

    #[test]
    fn drops_stray_and_second_releases() {
        let mut w = Watchdog::new(None);
        assert!(w.event(Released(Action::Hold), ms(0)).is_empty());
        w.event(Pressed(Action::Hold), ms(10));
        assert_eq!(w.event(Released(Action::Hold), ms(200)), [up(190)]);
        assert!(w.event(Released(Action::Hold), ms(230)).is_empty(), "the chord's other key came up");
    }

    #[test]
    fn a_press_after_a_lost_release_is_a_press_and_nothing_else() {
        let mut w = Watchdog::new(None);
        w.event(Pressed(Action::Hold), ms(0));
        assert!(w.tick(ms(60_000)).is_empty(), "a long hold is not stuck without evidence");
        assert_eq!(w.event(Pressed(Action::Hold), ms(60_000)), [DOWN]);
        assert_eq!(w.event(Released(Action::Hold), ms(60_400)), [up(400)], "held counts from the second press");
    }

    #[test]
    fn doubled_edges_are_one_press() {
        let mut w = Watchdog::new(None);
        assert_eq!(w.event(Pressed(Action::Hold), ms(0)), [DOWN]);
        assert!(w.event(Pressed(Action::Hold), ms(1)).is_empty());
        assert_eq!(w.event(Released(Action::Hold), ms(4000)), [up(4000)]);
        assert!(w.event(Released(Action::Hold), ms(4001)).is_empty());
    }

    #[test]
    fn repeating_source_drops_repeats_while_held() {
        let mut w = Watchdog::new(Some(ms(550)));
        assert_eq!(w.event(Pressed(Action::Hold), ms(0)), [DOWN]);
        for t in (500..3000).step_by(30) {
            assert!(w.event(Pressed(Action::Hold), ms(t)).is_empty(), "repeat at {t}");
            assert!(w.tick(ms(t)).is_empty(), "tick at {t}");
        }
    }

    #[test]
    fn reports_the_key_up_two_seconds_after_repeats_stop_with_the_real_hold_time() {
        let mut w = Watchdog::new(Some(ms(550)));
        w.event(Pressed(Action::Hold), ms(0));
        w.event(Pressed(Action::Hold), ms(500));
        w.event(Pressed(Action::Hold), ms(530));
        assert!(w.needs_tick());
        assert!(w.tick(ms(2529)).is_empty());
        assert_eq!(w.tick(ms(2530)), [up(530)]);
        assert!(!w.needs_tick());
        assert!(w.event(Released(Action::Hold), ms(2600)).is_empty(), "late real release is dropped");
        assert_eq!(w.event(Pressed(Action::Hold), ms(3000)), [DOWN]);
    }

    #[test]
    fn a_tap_without_a_release_on_a_repeating_source_still_reads_as_a_tap() {
        let mut w = Watchdog::new(Some(ms(550)));
        w.event(Pressed(Action::Hold), ms(0));
        assert_eq!(w.tick(ms(2000)), [up(0)]);
        w.event(Pressed(Action::Hold), ms(5000));
        assert_eq!(w.event(Pressed(Action::Hold), ms(6200)), [up(0), DOWN], "second tap before the watchdog fired");
    }

    /// Looks every 25 ms from `from` to `to`, and returns when the key was reported up and for how long it was held.
    fn look(w: &mut Watchdog, down: impl Fn(u64) -> Option<bool>, from: u64, to: u64) -> Option<(u64, KeyEdge)> {
        (from..=to).step_by(25).find_map(|t| w.look(Action::Hold, down(t), ms(t)).map(|e| (t, e)))
    }

    #[test]
    fn a_lost_release_is_noticed_and_counts_until_the_key_was_last_seen_down() {
        let mut w = Watchdog::new(None);
        w.event(Pressed(Action::Hold), ms(0));
        assert_eq!(look(&mut w, |t| Some(t < 900), 0, 3000), Some((1100, up(875))));
        assert!(w.event(Released(Action::Hold), ms(1200)).is_empty(), "the real release, late");
        assert_eq!(w.event(Pressed(Action::Hold), ms(2000)), [DOWN]);
    }

    #[test]
    fn a_tap_whose_release_was_lost_stays_a_tap_however_late_the_looks_are() {
        let mut w = Watchdog::new(None);
        w.event(Pressed(Action::Hold), ms(0));
        w.look(Action::Hold, Some(true), ms(1));
        assert_eq!(w.look(Action::Hold, Some(false), ms(5000)), None);
        assert_eq!(w.look(Action::Hold, Some(false), ms(5200)), Some(up(1)));
    }

    #[test]
    fn a_key_state_that_fails_or_never_saw_the_key_ends_nothing() {
        for state in [Some(false), None] {
            let mut w = Watchdog::new(None);
            w.event(Pressed(Action::Hold), ms(0));
            assert_eq!(look(&mut w, |_| state, 0, 60_000), None, "{state:?}");
        }
        let mut w = Watchdog::new(None);
        w.event(Pressed(Action::Hold), ms(0));
        let fails_after_a_second = |t| if t < 1000 { Some(true) } else { None };
        assert_eq!(look(&mut w, fails_after_a_second, 0, 60_000), None);
    }

    #[test]
    fn only_an_unbroken_200_ms_counts_as_up() {
        let mut w = Watchdog::new(None);
        w.event(Pressed(Action::Hold), ms(0));
        let flickers = |t: u64| match t % 200 {
            0 => Some(true),
            100 => None,
            _ => Some(false),
        };
        assert_eq!(look(&mut w, flickers, 0, 10_000), None);
    }

    #[test]
    fn a_second_press_is_looked_at_afresh() {
        let mut w = Watchdog::new(None);
        w.event(Pressed(Action::Hold), ms(0));
        w.look(Action::Hold, Some(true), ms(1));
        w.event(Pressed(Action::Hold), ms(1000));
        assert_eq!(look(&mut w, |_| Some(false), 1000, 5000), None, "this press was never seen down");
        assert_eq!(w.look(Action::Toggle, Some(false), ms(6000)), None, "nothing is held");
    }

    #[test]
    fn actions_are_independent() {
        let mut w = Watchdog::new(Some(ms(550)));
        w.event(Pressed(Action::Hold), ms(0));
        w.event(Pressed(Action::PasteLast), ms(1000));
        assert_eq!(w.tick(ms(2000)), [up(0)]);
        assert_eq!(w.tick(ms(3000)), [KeyEdge::Up { action: Action::PasteLast, held: ms(0) }]);
    }
}
