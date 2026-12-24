//! When the dictation model has been idle long enough to give its memory back. The next key down reloads it while the
//! take is already recording.

use std::time::Duration;
use vf_core::UnloadAfter;

pub fn should_unload(idle_for: Duration, after: UnloadAfter) -> bool {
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
