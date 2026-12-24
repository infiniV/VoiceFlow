//! When the dictation model has been idle long enough to give its memory back. The next key down reloads it while the
//! take is already recording.

use std::time::Duration;
use vf_core::UnloadAfter;

/// `e2e`: milliseconds that count instead of the setting; 0 for the setting.
#[cfg(feature = "e2e")]
pub static TEST_LIMIT_MS: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

#[cfg(feature = "e2e")]
fn test_limit() -> Option<Duration> {
    let ms = TEST_LIMIT_MS.load(std::sync::atomic::Ordering::Acquire);
    (ms > 0).then(|| Duration::from_millis(ms))
}

#[cfg(not(feature = "e2e"))]
fn test_limit() -> Option<Duration> {
    None
}

/// The longest wait between two looks at how long the worker has been idle.
pub fn look_every() -> Duration {
    test_limit().unwrap_or(Duration::MAX)
}

pub fn should_unload(idle_for: Duration, after: UnloadAfter) -> bool {
    if let Some(limit) = test_limit() {
        return idle_for >= limit;
    }
    after.duration().is_some_and(|d| idle_for >= d)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unloads_only_after_the_chosen_time() {
        let mins = |m: u64| Duration::from_secs(m * 60);
        let short = Duration::from_millis(1);
        for (after, limit) in [(UnloadAfter::Min5, 5), (UnloadAfter::Min15, 15), (UnloadAfter::Hour1, 60)] {
            assert!(!should_unload(mins(limit) - short, after), "{after:?}");
            assert!(should_unload(mins(limit), after), "{after:?}");
        }
        assert!(!should_unload(mins(100 * 60), UnloadAfter::Never));
    }
}
