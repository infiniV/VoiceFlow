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
                    self.held.insert(a, Press { first: now, last: now });
                    return vec![KeyEdge::Down(a)];
                };
                if now.saturating_sub(p.last) < self.repeat_gap.unwrap_or(DOUBLED) {
                    if self.repeat_gap.is_some() {
                        p.last = now;
                    }
                    return vec![];
                }
                let held = p.last - p.first;
                *p = Press { first: now, last: now };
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

    #[test]
    fn actions_are_independent() {
        let mut w = Watchdog::new(Some(ms(550)));
        w.event(Pressed(Action::Hold), ms(0));
        w.event(Pressed(Action::PasteLast), ms(1000));
        assert_eq!(w.tick(ms(2000)), [up(0)]);
        assert_eq!(w.tick(ms(3000)), [KeyEdge::Up { action: Action::PasteLast, held: ms(0) }]);
    }
}
