//! The app's side of [`vf_audio::Mics`]: where the proof is stored, and which devices there are.

use crate::core::Core;
use std::sync::Arc;
use vf_audio::Mics;
use vf_audio::first_word::Proofs;
use vf_store::Store;

/// The store's `meta` row with what is known about each microphone, as JSON.
const PROOFS: &str = "mic_first_words";

pub fn mics(store: &Arc<Store>) -> Mics {
    let proofs = match store.meta(PROOFS) {
        Ok(Some(json)) => serde_json::from_str(&json).unwrap_or_else(|e| {
            log::warn!("what was known about the microphones is unreadable, so they stay open: {e}");
            Proofs::default()
        }),
        Ok(None) => Proofs::default(),
        Err(e) => {
            log::warn!("reading what is known about the microphones: {e:#}");
            Proofs::default()
        }
    };
    let store = store.clone();
    let save = move |p: &Proofs| {
        if let Err(e) = serde_json::to_string(p).map_err(Into::into).and_then(|json| store.set_meta(PROOFS, &json)) {
            log::warn!("saving what is known about the microphones: {e:#}");
        }
    };
    #[cfg(feature = "e2e")]
    if crate::core::headless() {
        return Mics::new(crate::e2e::mic::Pretend, proofs, save);
    }
    Mics::new(vf_audio::System, proofs, save)
}

/// Says once that a headset's microphone was passed over. It waits until the pill is free, and counts only when shown.
pub fn tell_skipped(core: &Core) {
    if let Some(s) = core.mics.untold().filter(|_| core.settings().ui.overlay)
        && crate::pill::skipped_headset(core, s.using)
    {
        core.mics.told();
    }
}
