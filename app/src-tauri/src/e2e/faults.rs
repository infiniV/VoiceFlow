//! What an agent can switch on for texts and endings that no recording here produces.

use std::sync::Mutex;
use std::sync::atomic::{AtomicU32, Ordering};
use vf_core::SttResult;

static DEAF_DECODES: AtomicU32 = AtomicU32::new(0);

/// The next `decodes` transcripts of a running take come back empty.
pub fn deafen(decodes: u32) {
    DEAF_DECODES.store(decodes, Ordering::Release);
}

static HEARD: Mutex<Option<String>> = Mutex::new(None);

/// The next transcript of a running take is `text`, whatever the recording says.
pub fn hear(text: String) {
    *crate::core::lock(&HEARD) = Some(text);
}

pub fn on_decode(result: anyhow::Result<SttResult>) -> anyhow::Result<SttResult> {
    let deaf = DEAF_DECODES.try_update(Ordering::AcqRel, Ordering::Acquire, |n| n.checked_sub(1)).is_ok();
    let heard = if deaf { Some(String::new()) } else { crate::core::lock(&HEARD).take() };
    result.map(|r| if let Some(text) = heard { SttResult { text, ..r } } else { r })
}
