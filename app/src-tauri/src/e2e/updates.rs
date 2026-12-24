//! An updater against a server on this computer, for a run that asks for one with `VOICEFLOW_UPDATES`:
//! `{"url": .., "key": .., "version": .., "tick_ms": ..}`. Without it a test build has none, like every checkout.
//! `VOICEFLOW_UPDATES_VERSION` stands above the version there: the "new release" of a test is the same program again.

use serde::Deserialize;
use std::time::Duration;
use vf_core::{Profile, ProfileKind};

#[derive(Deserialize)]
struct Pretended {
    url: String,
    key: String,
    version: String,
    tick_ms: u64,
}

pub fn pretended() -> Option<(vf_update::Config, Duration)> {
    let profile = Profile::current();
    let p: Pretended = serde_json::from_str(&std::env::var("VOICEFLOW_UPDATES").ok()?).ok()?;
    // Never the real server, and never the user's own folder.
    if profile.kind != ProfileKind::Test || !p.url.starts_with("http://127.0.0.1:") {
        log::error!("VOICEFLOW_UPDATES is only for a test folder and a server on this computer");
        return None;
    }
    let version = std::env::var("VOICEFLOW_UPDATES_VERSION").unwrap_or(p.version);
    let config = crate::updates::config_for(profile, p.url, vf_update::Key::parse(&p.key)?, &version).ok()?;
    Some((config, Duration::from_millis(p.tick_ms)))
}
