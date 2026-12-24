use std::time::{Duration, Instant};

/// Quiet time after the last read before the clipboard changes again.
pub(crate) const READ_QUIET: Duration = Duration::from_millis(100);

/// Longest wait for that quiet.
pub(crate) const RESTORE_CAP: Duration = Duration::from_millis(1500);

/// What goes on the clipboard once the target has stopped reading the pasted text.
#[derive(Debug)]
pub(crate) struct Pending<T> {
    next: T,
    since: Instant,
    last_read: Option<Instant>,
}

impl<T> Pending<T> {
    /// `last_read`: when the target read the text, `None` where this desktop does not say.
    pub fn new(next: T, since: Instant, last_read: Option<Instant>) -> Pending<T> {
        Pending { next, since, last_read }
    }

    #[cfg_attr(not(target_os = "linux"), allow(dead_code, reason = "only the Wayland clipboard sees reads"))]
    pub fn on_read(&mut self, now: Instant) {
        self.last_read = Some(now);
    }

    pub fn deadline(&self) -> Instant {
        let cap = self.since + RESTORE_CAP;
        self.last_read.map_or(cap, |read| (read + READ_QUIET).min(cap))
    }

    pub fn into_next(self) -> T {
        self.next
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ms(t0: Instant, n: u64) -> Instant {
        t0 + Duration::from_millis(n)
    }

    #[test]
    fn comes_back_100_ms_after_the_last_read_and_never_past_the_cap() {
        let t0 = Instant::now();
        let mut p = Pending::new("before", t0, Some(t0));
        assert_eq!(p.deadline(), ms(t0, 100));
        for n in (0..1500).step_by(50) {
            p.on_read(ms(t0, n));
        }
        assert_eq!(p.deadline(), ms(t0, 1500));
        assert_eq!(p.into_next(), "before");
    }

    #[test]
    fn waits_the_whole_cap_where_nobody_says_who_read() {
        let t0 = Instant::now();
        assert_eq!(Pending::new((), t0, None).deadline(), ms(t0, 1500));
    }
}
