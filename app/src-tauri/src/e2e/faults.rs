//! Faults an agent can switch on, for endings that no recording produces on demand.

use std::sync::atomic::{AtomicU32, Ordering};
use vf_core::SttResult;

static DEAF_DECODES: AtomicU32 = AtomicU32::new(0);

/// The next `decodes` transcripts of a running take come back empty.
pub fn deafen(decodes: u32) {
    DEAF_DECODES.store(decodes, Ordering::Release);
}

pub fn on_decode(result: anyhow::Result<SttResult>) -> anyhow::Result<SttResult> {
    let deaf = DEAF_DECODES.try_update(Ordering::AcqRel, Ordering::Acquire, |n| n.checked_sub(1)).is_ok();
    result.map(|r| if deaf { SttResult { text: String::new(), ..r } } else { r })
}
