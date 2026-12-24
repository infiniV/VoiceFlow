use crate::{Action, HotkeyEvent};
use std::collections::HashMap;
use std::time::Duration;

/// How long a press may outlive the physical release before the watchdog releases it (R10).
pub const STUCK_AFTER: Duration = Duration::from_secs(2);

/// Sits between a backend and the runtime. It drops duplicate presses and stray releases, and
/// re-arms a press whose release never came. Time is a `Duration` from any fixed origin.
///
/// A backend that repeats presses while a key is held (GNOME's portal sends `Activated` every
/// 30 ms) gives `repeat_gap`: the key counts as physically up once presses stop for that long, and
/// the watchdog releases it `STUCK_AFTER` past the last press. A backend that never repeats passes
/// `None`: any second press is a new press after a lost release, so it re-arms at once.
#[derive(Debug)]
pub struct Watchdog {
    repeat_gap: Option<Duration>,
    held: HashMap<Action, Duration>,
}

impl Watchdog {
    pub fn new(repeat_gap: Option<Duration>) -> Self {
        Watchdog { repeat_gap, held: HashMap::new() }
    }

    pub fn event(&mut self, ev: HotkeyEvent, now: Duration) -> Vec<HotkeyEvent> {
        match ev {
            HotkeyEvent::Pressed(a) => match self.held.insert(a, now) {
                None => vec![ev],
                Some(last) => match self.repeat_gap {
                    Some(gap) if now.saturating_sub(last) < gap => vec![],
                    _ => vec![HotkeyEvent::Released(a), ev],
                },
            },
            HotkeyEvent::Released(a) => match self.held.remove(&a) {
                Some(_) => vec![ev],
                None => vec![],
            },
        }
    }

    pub fn tick(&mut self, now: Duration) -> Vec<HotkeyEvent> {
        if self.repeat_gap.is_none() {
            return vec![];
        }
        let stuck: Vec<Action> = Action::ALL
            .into_iter()
            .filter(|a| self.held.get(a).is_some_and(|last| now >= *last + STUCK_AFTER))
            .collect();
        for a in &stuck {
            self.held.remove(a);
        }
        stuck.into_iter().map(HotkeyEvent::Released).collect()
    }

    pub fn needs_tick(&self) -> bool {
        self.repeat_gap.is_some() && !self.held.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use HotkeyEvent::{Pressed, Released};

    fn ms(n: u64) -> Duration {
        Duration::from_millis(n)
    }

    #[test]
    fn passes_a_clean_press_and_release() {
        let mut w = Watchdog::new(None);
        assert_eq!(w.event(Pressed(Action::Hold), ms(0)), [Pressed(Action::Hold)]);
        assert_eq!(w.event(Released(Action::Hold), ms(900)), [Released(Action::Hold)]);
        assert!(w.tick(ms(10_000)).is_empty());
    }

    #[test]
    fn drops_stray_release() {
        let mut w = Watchdog::new(None);
        assert!(w.event(Released(Action::Hold), ms(0)).is_empty());
    }

    #[test]
    fn non_repeating_source_rearms_on_next_press() {
        let mut w = Watchdog::new(None);
        w.event(Pressed(Action::Hold), ms(0));
        assert!(w.tick(ms(60_000)).is_empty(), "a long hold is not stuck without evidence");
        assert_eq!(w.event(Pressed(Action::Hold), ms(60_000)), [Released(Action::Hold), Pressed(Action::Hold)]);
    }

    #[test]
    fn repeating_source_drops_repeats_while_held() {
        let mut w = Watchdog::new(Some(ms(550)));
        assert_eq!(w.event(Pressed(Action::Hold), ms(0)), [Pressed(Action::Hold)]);
        for t in (500..3000).step_by(30) {
            assert!(w.event(Pressed(Action::Hold), ms(t)).is_empty(), "repeat at {t}");
            assert!(w.tick(ms(t)).is_empty(), "tick at {t}");
        }
    }

    #[test]
    fn releases_two_seconds_after_repeats_stop() {
        let mut w = Watchdog::new(Some(ms(550)));
        w.event(Pressed(Action::Hold), ms(0));
        w.event(Pressed(Action::Hold), ms(500));
        w.event(Pressed(Action::Hold), ms(530));
        assert!(w.needs_tick());
        assert!(w.tick(ms(2529)).is_empty());
        assert_eq!(w.tick(ms(2530)), [Released(Action::Hold)]);
        assert!(!w.needs_tick());
        assert!(w.event(Released(Action::Hold), ms(2600)).is_empty(), "late real release is dropped");
        assert_eq!(w.event(Pressed(Action::Hold), ms(3000)), [Pressed(Action::Hold)]);
    }

    #[test]
    fn repeating_source_rearms_a_press_after_the_gap() {
        let mut w = Watchdog::new(Some(ms(550)));
        w.event(Pressed(Action::Toggle), ms(0));
        assert_eq!(w.event(Pressed(Action::Toggle), ms(1200)), [Released(Action::Toggle), Pressed(Action::Toggle)]);
    }

    #[test]
    fn actions_are_independent() {
        let mut w = Watchdog::new(Some(ms(550)));
        w.event(Pressed(Action::Hold), ms(0));
        w.event(Pressed(Action::PasteLast), ms(1000));
        assert_eq!(w.tick(ms(2000)), [Released(Action::Hold)]);
        assert_eq!(w.tick(ms(3000)), [Released(Action::PasteLast)]);
    }
}
