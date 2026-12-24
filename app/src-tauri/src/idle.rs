//! Frees the dictation STT worker's memory after `stt.unload_after` without use; reloads it on key-down.

use crate::core::{Core, since_start_ms};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::Duration;
use vf_core::UnloadAfter;

const TICK: Duration = Duration::from_secs(30);

/// Milliseconds since process start at the last dictation use.
static LAST_USE: AtomicU64 = AtomicU64::new(0);
/// True while the dictation phase is `Idle`; the runtime actor sets it on every phase change.
static IDLE: AtomicBool = AtomicBool::new(true);

pub fn touch() {
    LAST_USE.store(since_start_ms() as u64, Ordering::Relaxed);
}

/// Called by the runtime actor on each phase change. Leaving a session counts as a use, so the idle clock
/// starts when the dictation ends, not when it began.
pub fn set_idle(idle: bool) {
    IDLE.store(idle, Ordering::Relaxed);
    touch();
}

/// Reloads the dictation model if an idle unload dropped it. Audio buffers in the capture channel meanwhile.
pub async fn ensure_loaded(core: &Core) {
    touch();
    if core.stt.info().is_some() {
        return;
    }
    let s = core.settings();
    if let Err(e) = core.load_model(&core.stt, &s.stt.model, s.stt.compute).await {
        log::error!("reloading {} after an idle unload: {e:#}", s.stt.model.0);
    }
}

pub fn should_unload(last_use_ms: u64, now_ms: u64, after: UnloadAfter, idle: bool) -> bool {
    let Some(d) = after.duration() else { return false };
    idle && now_ms.saturating_sub(last_use_ms) >= d.as_millis() as u64
}

pub fn spawn_reaper(core: Arc<Core>) {
    touch();
    tauri::async_runtime::spawn(async move {
        let mut tick = tokio::time::interval(TICK);
        loop {
            tick.tick().await;
            let after = core.settings().stt.unload_after;
            let now = since_start_ms() as u64;
            let last = LAST_USE.load(Ordering::Relaxed);
            if core.stt.info().is_some() && should_unload(last, now, after, IDLE.load(Ordering::Relaxed)) {
                log::info!("dictation model idle for {} s; unloading", now.saturating_sub(last) / 1000);
                core.stt.unload().await;
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reaper_decision() {
        const MIN: u64 = 60_000;
        let t0 = 1_000;
        let rows: &[(u64, UnloadAfter, bool, bool)] = &[
            (t0 + 100 * 60 * MIN, UnloadAfter::Never, true, false),
            (t0 + 5 * MIN - 1, UnloadAfter::Min5, true, false),
            (t0 + 5 * MIN, UnloadAfter::Min5, true, true),
            (t0 + 5 * MIN, UnloadAfter::Min5, false, false),
            (t0 + 15 * MIN - 1, UnloadAfter::Min15, true, false),
            (t0 + 15 * MIN, UnloadAfter::Min15, true, true),
            (t0 + 60 * MIN - 1, UnloadAfter::Hour1, true, false),
            (t0 + 60 * MIN, UnloadAfter::Hour1, true, true),
            (t0 + 60 * MIN, UnloadAfter::Hour1, false, false),
            (0, UnloadAfter::Min5, true, false),
        ];
        for &(now, after, idle, want) in rows {
            assert_eq!(should_unload(t0, now, after, idle), want, "now={now} {after:?} idle={idle}");
        }
    }
}
