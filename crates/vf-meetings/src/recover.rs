use crate::wav;
use std::path::Path;
use vf_core::{Recording, RecordingId, RecordingState};

#[derive(Debug, Clone, PartialEq)]
pub struct Recovered {
    pub id: RecordingId,
    pub duration_ms: u64,
    pub channels: u8,
}

/// Repairs the WAVs of rows left `Recording` or `Paused` by a crash and returns their corrected durations.
/// A relative `audio_path` is resolved against `dir`. Rows whose file is missing or unreadable are left out of the
/// result (and logged), so the caller can mark them failed.
pub fn recover(dir: &Path, rows: &[Recording]) -> Vec<Recovered> {
    rows.iter()
        .filter(|r| matches!(r.state, RecordingState::Recording | RecordingState::Paused))
        .filter_map(|r| {
            let path = dir.join(&r.audio_path);
            match wav::repair(&path) {
                Ok(info) => {
                    let duration_ms = info.frames_on_disk() * 1000 / info.sample_rate.max(1) as u64;
                    log::info!("recovered recording {} ({duration_ms} ms, {} ch)", r.id.0, info.channels);
                    Some(Recovered { id: r.id, duration_ms, channels: info.channels.min(u8::MAX as u16) as u8 })
                }
                Err(e) => {
                    log::warn!("recording {} not recoverable from {}: {e:#}", r.id.0, path.display());
                    None
                }
            }
        })
        .collect()
}
