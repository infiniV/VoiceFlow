//! What happens to takes nobody is recording: a take the last run left behind is transcribed into history at the next
//! start, and audio older than a day is deleted.

use super::{audio_path, blank_row, decode, finish_row, samples_ms};
use crate::core::{Core, now_iso};
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;
use vf_core::{
    DictationRecord, Empty, HistoryQuery, Kept, MIN_TAKE_MS, ModelId, ModelStatus, Outcome, SAMPLE_RATE, SentTo,
    remove_inside,
};
use vf_store::NewTake;

const SWEEP_EVERY: Duration = Duration::from_secs(60 * 60);
/// A download takes minutes, so the takes made during it are among the newest.
const WAITING_MOST: u32 = 200;

/// Finds the takes the last run did not finish. Call it before a new take can start. It goes by the files, so it also
/// finds one whose row was never written.
pub fn unfinished(core: &Core) -> Vec<DictationRecord> {
    let mut lost = Vec::new();
    let files = std::fs::read_dir(&core.paths.takes).map(|d| d.flatten().map(|e| e.path()).collect::<Vec<_>>());
    for path in files.unwrap_or_default().into_iter().filter(|p| p.extension().is_some_and(|e| e == "wav")) {
        match unfinished_file(core, &path) {
            Ok(rec) => lost.extend(rec),
            Err(e) => log::error!("recovering {}: {e:#}", path.display()),
        }
    }
    for mut rec in core.store.unfinished_takes().unwrap_or_default() {
        if !lost.iter().any(|l| l.id == rec.id) {
            let error = "the audio file is missing after a crash".into();
            finish_row(core, &mut rec, Outcome::Failed { error }, Path::new(""));
        }
    }
    lost
}

fn unfinished_file(core: &Core, path: &Path) -> anyhow::Result<Option<DictationRecord>> {
    let uid = path.file_stem().unwrap_or_default().to_string_lossy().into_owned();
    let row = core.store.take_by_uid(&uid)?;
    if let Some(r) = &row
        && r.outcome.is_some()
    {
        if !r.has_audio {
            remove_inside(&core.paths.takes, path)?;
        }
        return Ok(None);
    }
    let audio_ms = samples_ms(vf_audio::repair_mono(path, SAMPLE_RATE)?);
    if audio_ms < MIN_TAKE_MS {
        match row.and_then(|r| r.id) {
            Some(id) => core.store.delete_dictation(id)?,
            None => drop(remove_inside(&core.paths.takes, path)?),
        }
        return Ok(None);
    }
    let mut rec = match row {
        Some(r) => r,
        None => {
            let s = core.settings();
            let mut rec = blank_row(now_iso(), None, s.stt.model.clone());
            rec.sent_to = SentTo::Unknown;
            let audio = audio_path(&core.paths, &uid);
            let take = NewTake { uid: &uid, audio: &audio, language: &s.stt.language, record: &rec };
            rec.id = Some(core.store.begin_take(&take)?);
            rec
        }
    };
    rec.audio_ms = audio_ms;
    Ok(Some(rec))
}

/// Transcribes the takes [`unfinished`] found, one after the other, into history. Nothing is pasted or copied.
pub fn recover(core: &Arc<Core>, lost: Vec<DictationRecord>) {
    if lost.is_empty() {
        return;
    }
    let core = core.clone();
    tauri::async_runtime::spawn(async move {
        for mut rec in lost {
            let outcome = match transcribe(&core, &mut rec).await {
                Ok(outcome) => outcome,
                Err(e) => Outcome::Failed { error: format!("{e:#}") },
            };
            log::info!("a dictation from before the restart: {} ms of audio, {} chars", rec.audio_ms, rec.pasted.len());
            let found = matches!(outcome, Outcome::Kept { .. });
            finish_row(&core, &mut rec, outcome, Path::new(""));
            if found {
                crate::pill::recovered(&core);
            }
        }
    });
}

/// A take that failed only because the speech model was not on disk yet, and that still has its audio.
fn waits_for_model(rec: &DictationRecord) -> bool {
    let missing = decode::Retry::ModelMissing(rec.stt_model.clone()).to_string();
    rec.has_audio && matches!(&rec.outcome, Some(Outcome::Failed { error }) if *error == missing)
}

/// Writes down the takes that were recorded while the speech model was still downloading, oldest first. The text goes to
/// history, and to the box in setup if that is open. Call it when a model has arrived; without one it does nothing.
pub async fn write_waiting(core: &Core) {
    let ready = |id: &ModelId| core.model(id).is_some_and(|m| core.downloader.status(&m) == ModelStatus::Ready);
    if !ready(&core.settings().stt.model) {
        return;
    }
    let newest = HistoryQuery { search: None, offset: 0, limit: WAITING_MOST };
    let rows = core.store.list_dictations(&newest).map(|p| p.items).unwrap_or_else(|e| {
        log::warn!("looking for dictations that wait for the speech model: {e:#}");
        Vec::new()
    });
    for id in rows.iter().rev().filter(|r| waits_for_model(r)).filter_map(|r| r.id) {
        // Read again: the user may have tried it again or deleted it since.
        let Some(mut rec) = core.store.dictation(id).ok().flatten().filter(waits_for_model) else { continue };
        let outcome = match transcribe(core, &mut rec).await {
            Ok(Outcome::Kept { .. }) => Outcome::Kept { why: Kept::Retry },
            Ok(outcome) => outcome,
            Err(e) => Outcome::Failed { error: format!("{e:#}") },
        };
        if core.store.dictation(id).ok().flatten().is_some_and(|r| waits_for_model(&r)) {
            log::info!("dictation {} waited for the speech model: {} chars", id.0, rec.pasted.chars().count());
            finish_row(core, &mut rec, outcome, Path::new(""));
        }
    }
}

async fn transcribe(core: &Core, rec: &mut DictationRecord) -> anyhow::Result<Outcome> {
    let id = rec.id.ok_or(decode::Retry::NotFound)?;
    let wav = core.store.dictation_audio(id)?.ok_or(decode::Retry::NoAudio)?;
    let s = core.settings();
    let there = core.model(&rec.stt_model).is_some_and(|m| core.downloader.status(&m) == ModelStatus::Ready);
    if !there {
        rec.stt_model = s.stt.model.clone();
    }
    let heard = decode::listen(&wav).await?;
    if let Err(e) = core.store.set_levels(id, &heard.levels()) {
        log::warn!("saving a dictation's loudness: {e:#}");
    }
    let opts = decode::options(core, rec, &s);
    let mut r = decode::redo(core, &wav, &rec.stt_model, s.stt.compute, opts.clone()).await?;
    if r.text.trim().is_empty() {
        let why = heard.nothing();
        if why == Empty::MissedSpeech {
            r = decode::ungated(core, &wav, &rec.stt_model, s.stt.compute, opts).await?;
        }
        if r.text.trim().is_empty() {
            return Ok(Outcome::Empty { why });
        }
    }
    let (text, _) = decode::after_rules(core, &s, rec.app.as_ref(), &r.text);
    rec.t_stt_ms = r.timings.decode_ms;
    decode::set_text(rec, &r, &text, &heard.quiet());
    if text.trim().is_empty() {
        return Ok(Outcome::Empty { why: Empty::NoSpeech });
    }
    Ok(Outcome::Kept { why: Kept::Restart })
}

/// Deletes what is due now and then every hour: rows past the history setting, and audio past its day.
pub fn sweep(core: &Arc<Core>) {
    let core = core.clone();
    tauri::async_runtime::spawn(async move {
        let mut tick = tokio::time::interval(SWEEP_EVERY);
        tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        loop {
            tick.tick().await;
            let (now, retention) = (now_iso(), core.settings().history.retention);
            let rows = core.store.apply_retention(retention, &now);
            let audio = core.store.sweep_audio(&now);
            match core.store.sweep_copies(retention) {
                Ok(0) => {}
                Ok(n) => log::info!("sweep: deleted {n} old copies of the history"),
                Err(e) => log::warn!("sweep: {e:#}"),
            }
            match rows.and_then(|r| Ok((r.len(), audio?.len()))) {
                Ok((0, 0)) => {}
                Ok((old, aged)) => log::info!("sweep: deleted {old} audio files with their rows and {aged} past a day"),
                Err(e) => log::warn!("sweep: {e:#}"),
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_take_with_audio_and_no_model_waits_for_one() {
        let failed = |error: &str| {
            let mut rec = blank_row(String::new(), None, ModelId("m".into()));
            rec.outcome = Some(Outcome::Failed { error: error.into() });
            rec
        };
        // `waitsForModel` in firstTake.ts reads the same words.
        let waiting = failed("model m is not downloaded");
        assert!(waits_for_model(&waiting));
        assert!(!waits_for_model(&DictationRecord { has_audio: false, ..waiting.clone() }));
        assert!(!waits_for_model(&DictationRecord { outcome: Some(Outcome::Cancelled), ..waiting.clone() }));
        assert!(!waits_for_model(&DictationRecord { outcome: None, ..waiting }));
        assert!(!waits_for_model(&failed("the speech worker stopped")));
    }
}
