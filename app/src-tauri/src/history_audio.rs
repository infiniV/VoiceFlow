//! Dictation audio kept for history (F4): the WAV each dictation leaves behind when "Keep dictation audio" is on,
//! the retention sweep that prunes old unsaved rows with their files, and re-transcription of a saved WAV.

use crate::core::{Core, now_iso};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;
use vf_core::{Channel, DictationId, ModelId, Retention, RulePhase, SAMPLE_RATE, SpeechEngine, SttOptions};
use vf_store::Store;

/// Ten minutes of 16 kHz mono; a held key longer than that keeps only the first ten minutes of audio.
pub const MAX_SAMPLES: usize = 10 * 60 * SAMPLE_RATE as usize;

const SWEEP_EVERY: Duration = Duration::from_secs(24 * 60 * 60);

/// Appends `chunk` to `pcm`, stopping at `MAX_SAMPLES`.
pub fn keep(pcm: &mut Vec<f32>, chunk: &[f32]) {
    let room = MAX_SAMPLES.saturating_sub(pcm.len());
    pcm.extend_from_slice(&chunk[..chunk.len().min(room)]);
}

/// Writes `pcm` (16 kHz mono) to `dir/<created_at-safe>.wav` as PCM16 and returns the path.
pub fn write_wav(dir: &Path, created_at: &str, pcm: &[f32]) -> anyhow::Result<PathBuf> {
    std::fs::create_dir_all(dir)?;
    let path = dir.join(format!("{}.wav", crate::core::file_name_safe(created_at)));
    let mut w = vf_audio::WavWriter::create(&path, 1, SAMPLE_RATE)?;
    w.write(pcm)?;
    w.finalize()?;
    Ok(path)
}

/// Deletes unsaved rows past `retention` and their audio files; returns the deleted files.
pub fn prune(store: &Store, retention: Retention, now: &str) -> anyhow::Result<Vec<PathBuf>> {
    store.apply_retention(retention, now)
}

/// Runs the retention sweep now and then every 24 h for the life of the app.
pub fn sweep(core: &Arc<Core>) {
    let core = core.clone();
    tauri::async_runtime::spawn(async move {
        let mut tick = tokio::time::interval(SWEEP_EVERY);
        tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        loop {
            tick.tick().await;
            let retention = core.settings().history.retention;
            match prune(&core.store, retention, &now_iso()) {
                Ok(gone) => log::info!("history retention {retention:?}: pruned, {} audio files deleted", gone.len()),
                Err(e) => log::warn!("history retention sweep: {e:#}"),
            }
        }
    });
}

/// Transcribes the dictation's saved WAV again with `model` (default: the dictation model) in the meetings
/// engine, so the dictation worker stays loaded. Returns the after-rules text; the row is not changed.
pub async fn retranscribe(core: &Core, id: DictationId, model: Option<ModelId>) -> anyhow::Result<String> {
    let rec = core.store.dictation(id)?.ok_or(Retranscribed::NotFound)?;
    let path = core.store.dictation_audio(id)?.filter(|p| p.is_file()).ok_or(Retranscribed::NoAudio)?;
    let s = core.settings();
    let model = model.unwrap_or(s.stt.model.clone());
    if !core.load_model(&core.meet_stt, &model, s.stt.compute).await? {
        return Err(Retranscribed::ModelMissing(model).into());
    }
    let opts = SttOptions { language: s.stt.language.clone(), vocabulary: Vec::new(), word_timestamps: false };
    let (tx, _rx) = tokio::sync::mpsc::channel(8);
    let r = core.meet_stt.transcribe_file(&path, Channel::Mono, opts, tx).await?;
    let after_rules = vf_text::rules::apply(&r.text, &s.text);
    let rules = core.store.rules().unwrap_or_default();
    let (text, _) = vf_text::replace::apply(&after_rules, &rules, rec.app.as_ref(), RulePhase::PostStt);
    log::info!("dictation {} re-transcribed with {}: {} chars", id.0, model.0, text.chars().count());
    Ok(text)
}

/// Failures the command maps to specific error codes.
#[derive(Debug)]
pub enum Retranscribed {
    NotFound,
    NoAudio,
    ModelMissing(ModelId),
}

impl std::fmt::Display for Retranscribed {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Retranscribed::NotFound => write!(f, "dictation not found"),
            Retranscribed::NoAudio => write!(f, "this dictation has no saved audio"),
            Retranscribed::ModelMissing(m) => write!(f, "model {} is not downloaded", m.0),
        }
    }
}

impl std::error::Error for Retranscribed {}

#[cfg(test)]
mod tests {
    use super::*;
    use vf_core::{AppId, Delivery, DictationRecord};

    fn record(created_at: &str) -> DictationRecord {
        DictationRecord {
            id: None,
            created_at: created_at.into(),
            app: Some(AppId("foot".into())),
            raw: "hi".into(),
            after_rules: "hi".into(),
            after_llm: None,
            pasted: "hi".into(),
            fin: None,
            edit_rate: None,
            audio_ms: 100,
            stt_model: ModelId("m".into()),
            llm_model: None,
            t_stt_ms: 0,
            t_tail_ms: 0,
            t_rules_ms: 0,
            t_llm_ms: None,
            t_paste_ms: 0,
            delivery: Delivery::Copied { reason: "test".into() },
            saved: false,
        }
    }

    #[test]
    fn writes_playable_wav() {
        let dir = tempfile::tempdir().unwrap();
        let pcm: Vec<f32> = (0..16_123).map(|i| ((i as f32) * 0.01).sin() * 0.5).collect();
        let path = write_wav(&dir.path().join("audio"), "2026-12-24T13:05:09.123Z", &pcm).unwrap();
        assert_eq!(path.file_name().unwrap(), "2026-12-24T13_05_09_123Z.wav");
        let mut r = hound::WavReader::open(&path).unwrap();
        let spec = r.spec();
        assert_eq!((spec.channels, spec.sample_rate, spec.bits_per_sample), (1, 16_000, 16));
        let back: Vec<i16> = r.samples::<i16>().map(Result::unwrap).collect();
        assert_eq!(back.len(), pcm.len());
        assert_eq!(back[100], (pcm[100] * i16::MAX as f32).round() as i16);
    }

    #[test]
    fn keep_caps_at_ten_minutes() {
        let mut pcm = vec![0.0; MAX_SAMPLES - 10];
        keep(&mut pcm, &[1.0; 25]);
        assert_eq!(pcm.len(), MAX_SAMPLES);
        keep(&mut pcm, &[1.0; 25]);
        assert_eq!(pcm.len(), MAX_SAMPLES);
    }

    #[test]
    fn sweep_deletes_files_of_pruned_rows() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open(&dir.path().join("voiceflow.db")).unwrap();
        let audio = dir.path().join("audio");
        let pcm = vec![0.1f32; 1600];
        let mut rows = Vec::new();
        for (at, saved) in [
            ("2026-10-01T00:00:00.000Z", false),
            ("2026-10-02T00:00:00.000Z", true),
            ("2026-12-23T00:00:00.000Z", false),
        ] {
            let path = write_wav(&audio, at, &pcm).unwrap();
            let id = store.insert_dictation(&record(at), Some(&path)).unwrap();
            store.set_saved(id, saved).unwrap();
            rows.push(path);
        }
        let gone = prune(&store, Retention::Days30, "2026-12-24T00:00:00.000Z").unwrap();
        assert_eq!(gone, vec![rows[0].clone()]);
        assert!(!rows[0].exists(), "pruned row's audio is deleted");
        assert!(rows[1].exists() && rows[2].exists(), "saved and recent rows keep their audio");
        assert_eq!(store.list_dictations(&Default::default()).unwrap().total, 2);
    }
}
