use std::time::{Duration, Instant};

use crate::RESTORE_CAP;

/// Quiet time after the target's last read before the previous clipboard comes back.
pub(crate) const READ_QUIET: Duration = Duration::from_millis(100);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
pub(crate) enum Role {
    Clipboard,
    Primary,
}

impl Role {
    pub fn index(self) -> usize {
        self as usize
    }
}

/// A remembered clipboard waiting to be put back after the target has read the transient text.
#[derive(Debug)]
pub(crate) struct Pending<T> {
    saved: [Option<T>; 2],
    armed: Option<Instant>,
    last_read: Option<Instant>,
}

#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
impl<T> Pending<T> {
    pub fn new(clipboard: T, primary: T) -> Pending<T> {
        Pending { saved: [Some(clipboard), Some(primary)], armed: None, last_read: None }
    }

    pub fn arm(&mut self, now: Instant) {
        self.armed = Some(now);
    }

    /// The target read a transient selection. Reads before the chord was sent (clipboard managers) don't count.
    pub fn on_read(&mut self, now: Instant) {
        self.last_read = Some(now);
    }

    /// Another client took over `role`: its saved contents must not overwrite the new owner.
    pub fn on_replaced(&mut self, role: Role) {
        self.saved[role.index()] = None;
    }

    pub fn is_empty(&self) -> bool {
        self.saved.iter().all(Option::is_none)
    }

    pub fn saved(&self, role: Role) -> Option<&T> {
        self.saved[role.index()].as_ref()
    }

    /// How long after the chord the restore fires, and whether the target's read triggered it.
    pub fn describe(&self, now: Instant) -> (Duration, bool) {
        let armed = self.armed.unwrap_or(now);
        (now.saturating_duration_since(armed), self.last_read.is_some_and(|r| r >= armed))
    }

    pub fn deadline(&self) -> Option<Instant> {
        let armed = self.armed?;
        let cap = armed + RESTORE_CAP;
        Some(match self.last_read {
            Some(read) if read >= armed => (read + READ_QUIET).min(cap),
            _ => cap,
        })
    }

    /// The per-role contents to put back, once due.
    pub fn take_due(&mut self, now: Instant) -> Option<[Option<T>; 2]> {
        if self.deadline().is_some_and(|d| now >= d) { Some(std::mem::take(&mut self.saved)) } else { None }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A clipboard with two selections whose owner is either the user's app or VoiceFlow's transient text.
    struct FakeClipboard {
        sel: [&'static str; 2],
        pending: Option<Pending<&'static str>>,
        restored_at: Option<Instant>,
    }

    impl FakeClipboard {
        fn new() -> FakeClipboard {
            FakeClipboard { sel: ["user clip", "user primary"], pending: None, restored_at: None }
        }
        fn set_transient(&mut self, text: &'static str) {
            self.pending = Some(Pending::new(self.sel[0], self.sel[1]));
            self.sel = [text, text];
        }
        fn other_app_copies(&mut self, role: Role, text: &'static str) {
            self.sel[role.index()] = text;
            if let Some(p) = &mut self.pending {
                p.on_replaced(role);
            }
        }
        fn target_reads(&mut self, now: Instant) {
            self.pending.as_mut().unwrap().on_read(now);
        }
        fn tick(&mut self, now: Instant) {
            if let Some(due) = self.pending.as_mut().and_then(|p| p.take_due(now)) {
                for (i, saved) in due.into_iter().enumerate() {
                    if let Some(s) = saved {
                        self.sel[i] = s;
                    }
                }
                self.pending = None;
                self.restored_at = Some(now);
            }
        }
        fn run_until(&mut self, t0: Instant, ms: u64) {
            for step in 0..=ms {
                self.tick(t0 + Duration::from_millis(step));
            }
        }
    }

    fn ms(t0: Instant, n: u64) -> Instant {
        t0 + Duration::from_millis(n)
    }

    #[test]
    fn restores_quiet_period_after_target_reads() {
        let t0 = Instant::now();
        let mut c = FakeClipboard::new();
        c.set_transient("dictated");
        c.pending.as_mut().unwrap().arm(t0);
        c.target_reads(ms(t0, 12));
        c.run_until(t0, 111);
        assert_eq!(c.sel, ["dictated", "dictated"]);
        c.run_until(t0, 112);
        assert_eq!(c.sel, ["user clip", "user primary"]);
        assert_eq!(c.restored_at, Some(ms(t0, 112)));
    }

    #[test]
    fn restores_at_cap_when_target_never_reads() {
        let t0 = Instant::now();
        let mut c = FakeClipboard::new();
        c.set_transient("dictated");
        c.pending.as_mut().unwrap().arm(t0);
        c.run_until(t0, 1499);
        assert_eq!(c.sel[0], "dictated");
        c.run_until(t0, 1500);
        assert_eq!(c.sel, ["user clip", "user primary"]);
        assert_eq!(c.restored_at, Some(ms(t0, 1500)));
    }

    #[test]
    fn reads_before_the_chord_do_not_count() {
        let t0 = Instant::now();
        let mut c = FakeClipboard::new();
        c.set_transient("dictated");
        c.target_reads(t0);
        c.run_until(t0, 2000);
        assert_eq!(c.sel[0], "dictated", "not armed: never restores");
        let armed = ms(t0, 150);
        c.pending.as_mut().unwrap().arm(armed);
        assert_eq!(c.pending.as_ref().unwrap().deadline(), Some(armed + RESTORE_CAP));
    }

    #[test]
    fn repeated_reads_extend_but_never_past_cap() {
        let t0 = Instant::now();
        let mut p = Pending::new("a", "b");
        p.arm(t0);
        for n in (0..1500).step_by(50) {
            p.on_read(ms(t0, n));
        }
        assert_eq!(p.deadline(), Some(ms(t0, 1500)));
        assert!(p.take_due(ms(t0, 1499)).is_none());
        assert!(p.take_due(ms(t0, 1500)).is_some());
    }

    #[test]
    fn selection_taken_by_another_app_is_not_overwritten() {
        let t0 = Instant::now();
        let mut c = FakeClipboard::new();
        c.set_transient("dictated");
        c.pending.as_mut().unwrap().arm(t0);
        c.other_app_copies(Role::Clipboard, "newer copy");
        c.target_reads(ms(t0, 5));
        c.run_until(t0, 200);
        assert_eq!(c.sel, ["newer copy", "user primary"]);
    }

    #[test]
    fn both_selections_replaced_leaves_nothing_to_restore() {
        let mut p = Pending::new("a", "b");
        p.on_replaced(Role::Clipboard);
        assert!(!p.is_empty());
        p.on_replaced(Role::Primary);
        assert!(p.is_empty());
    }
}
