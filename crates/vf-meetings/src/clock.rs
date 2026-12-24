use std::sync::OnceLock;
use std::time::{Duration, Instant};

pub trait Clock: Send + Sync {
    fn now_ms(&self) -> u64;
    /// Paces the recorder's writer thread: returns after about `ms`. A test clock may instead return once the test
    /// advances time.
    fn wait_ms(&self, ms: u64) {
        std::thread::sleep(Duration::from_millis(ms));
    }
}

/// `Instant`-based; never goes backwards.
#[derive(Default)]
pub struct MonotonicClock {}

impl Clock for MonotonicClock {
    fn now_ms(&self) -> u64 {
        static ORIGIN: OnceLock<Instant> = OnceLock::new();
        ORIGIN.get_or_init(Instant::now).elapsed().as_millis() as u64
    }
}
