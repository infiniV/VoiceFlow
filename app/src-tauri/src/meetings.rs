//! The end of a meeting recording, whoever ends it, and the transcripts that follow without anyone asking.

use crate::commands::AppError;
use crate::core::{ActiveMeeting, Core, lock, now_iso};
use crate::events::MeetingEvent;
use std::sync::Arc;
use std::time::Duration;
use tauri_specta::Event;
use vf_core::{JobKind, JobState, Recording, RecordingId, RecordingState};
use vf_meetings::Finished;

/// The transcripts that were started again after VoiceFlow closed on them, as a JSON list of recording ids. One that
/// is closed on twice may be what closes it.
const RESUMED: &str = "resumed_transcripts";
const SAVE_AGAIN: Duration = Duration::from_secs(5);

/// Emits `MeetingEvent` at 10 Hz while `id` is the active recording, and ends it when it has stopped by itself.
pub fn spawn_ticker(core: Arc<Core>, id: RecordingId) {
    tauri::async_runtime::spawn(async move {
        let mut tick = tokio::time::interval(Duration::from_millis(100));
        loop {
            tick.tick().await;
            let (ev, over) = {
                let mut active = lock(&core.meeting);
                let Some(a) = active.as_ref().filter(|a| a.id == id) else { return };
                let ((l, r), (mic, call)) = (a.recorder.levels(), a.recorder.sides());
                let ev = MeetingEvent {
                    id,
                    state: a.recorder.state(),
                    elapsed_ms: a.recorder.elapsed_ms(),
                    level_l: mic.then_some(l),
                    level_r: call.then_some(r),
                    call_quiet: a.recorder.call_is_quiet(),
                };
                let running = matches!(ev.state, RecordingState::Recording | RecordingState::Paused);
                (ev, if running { None } else { active.take() })
            };
            // Said first: putting the file right can take a while.
            ev.emit(&core.app).ok();
            if let Some(active) = over {
                if let Err(e) = finish(&core, active).await {
                    log::error!("ending meeting {}: {e:#}", id.0);
                }
                return;
            }
        }
    });
}

/// Ends a recording, saves it, tells the pages, and has it written down.
pub async fn finish(core: &Arc<Core>, active: ActiveMeeting) -> anyhow::Result<Recording> {
    let id = active.id;
    let fin = tauri::async_runtime::spawn_blocking(move || active.recorder.stop()).await??;
    let mut rec = core.store.recording(id)?.ok_or_else(|| anyhow::anyhow!("recording {} is gone", id.0))?;
    ended(&mut rec, &fin);
    if let Err(e) = core.store.update_recording(&rec) {
        // The database is on the same full disk. If it stays full, the next start repairs the row.
        log::error!("saving the end of meeting {}: {e:#}", id.0);
        save_later(core.clone(), id, fin);
    }
    MeetingEvent { id, state: rec.state, elapsed_ms: rec.duration_ms, level_l: None, level_r: None, call_quiet: false }
        .emit(&core.app)
        .ok();
    log::info!("meeting {} ended ({:?}): {} ms, {} ch", id.0, rec.state, rec.duration_ms, rec.channels);
    if rec.duration_ms > 0 && core.settings().meetings.auto_transcribe {
        write_down(core.clone(), id);
    }
    Ok(rec)
}

/// Ends the active recording (`only` this one, if given) without saving anything, for one that is about to be deleted.
pub async fn discard(core: &Core, only: Option<RecordingId>) {
    let active = {
        let mut active = lock(&core.meeting);
        if active.as_ref().is_some_and(|a| only.is_none_or(|id| a.id == id)) { active.take() } else { None }
    };
    if let Some(a) = active {
        tauri::async_runtime::spawn_blocking(move || a.recorder.stop().ok()).await.ok();
    }
}

fn ended(rec: &mut Recording, fin: &Finished) {
    rec.duration_ms = fin.duration_ms;
    rec.channels = fin.channels;
    rec.audio_path.clone_from(&fin.path);
    rec.state = fin.state;
    rec.updated_at = now_iso();
}

fn save_later(core: Arc<Core>, id: RecordingId, fin: Finished) {
    tauri::async_runtime::spawn(async move {
        loop {
            tokio::time::sleep(SAVE_AGAIN).await;
            let saved = core.store.recording(id).and_then(|rec| match rec {
                Some(mut rec) => {
                    ended(&mut rec, &fin);
                    core.store.update_recording(&rec)
                }
                None => Ok(()),
            });
            if saved.is_ok() {
                return;
            }
        }
    });
}

/// Starts a transcript nobody pressed a button for, so a reason it can't start is kept with the recording.
fn write_down(core: Arc<Core>, id: RecordingId) {
    tauri::async_runtime::spawn(async move {
        if let Err(e) = crate::commands::transcribe_impl(&core, id, None).await {
            log::warn!("recording {}: {}", id.0, e.message);
            if let Err(e) = set_job(&core, id, JobKind::Transcribe, JobState::Failed { error: e.message }) {
                log::error!("recording {}: {}", id.0, e.message);
            }
        }
    });
}

fn set_job(core: &Core, id: RecordingId, kind: JobKind, state: JobState) -> Result<(), AppError> {
    let Some(mut rec) = core.store.recording(id)? else { return Ok(()) };
    match kind {
        JobKind::Transcribe => rec.transcript = state.clone(),
        JobKind::Summarize => rec.summary = state.clone(),
    }
    rec.updated_at = now_iso();
    core.store.update_recording(&rec)?;
    core.emit_job(id, kind, state);
    Ok(())
}

fn unfinished(job: &JobState) -> bool {
    matches!(job, JobState::Queued | JobState::Running { .. })
}

/// Clears jobs that only the row still knows, so Stop works on them too.
pub fn forget_jobs(core: &Core, id: RecordingId) -> Result<(), AppError> {
    let Some(rec) = core.store.recording(id)? else { return Ok(()) };
    for (kind, job) in [(JobKind::Transcribe, &rec.transcript), (JobKind::Summarize, &rec.summary)] {
        if unfinished(job) {
            set_job(core, id, kind, JobState::Idle)?;
        }
    }
    Ok(())
}

#[derive(Debug, PartialEq)]
enum AfterClosing {
    Resume,
    GiveUp,
}

/// What to do with a transcript that was waiting or being written when VoiceFlow closed.
fn after_closing(rec: &Recording, resumed: &[i64]) -> Option<AfterClosing> {
    unfinished(&rec.transcript).then(|| match resumed.contains(&rec.id.0) {
        true => AfterClosing::GiveUp,
        false => AfterClosing::Resume,
    })
}

fn resumed(core: &Core) -> Vec<i64> {
    let list = core.store.meta(RESUMED).ok().flatten();
    list.and_then(|l| serde_json::from_str(&l).ok()).unwrap_or_default()
}

fn set_resumed(core: &Core, ids: &[i64]) -> anyhow::Result<()> {
    core.store.set_meta(RESUMED, &serde_json::to_string(ids)?)
}

/// Takes up the jobs VoiceFlow closed on, once each, and writes down the recordings it has just repaired. A summary is
/// not started again: that would send the text to a service without anyone asking.
pub fn resume(core: &Arc<Core>, repaired: &[RecordingId]) -> anyhow::Result<()> {
    let mut tried = resumed(core);
    let always = core.settings().meetings.auto_transcribe;
    for rec in core.store.recordings()? {
        if unfinished(&rec.summary) {
            let error = "VoiceFlow closed while writing it".into();
            set_job(core, rec.id, JobKind::Summarize, JobState::Failed { error })
                .map_err(|e| anyhow::anyhow!(e.message))?;
        }
        match after_closing(&rec, &tried) {
            Some(AfterClosing::GiveUp) => {
                let error = "VoiceFlow closed twice while writing it down".into();
                set_job(core, rec.id, JobKind::Transcribe, JobState::Failed { error })
                    .map_err(|e| anyhow::anyhow!(e.message))?;
                tried.retain(|id| *id != rec.id.0);
                set_resumed(core, &tried)?;
            }
            Some(AfterClosing::Resume) => {
                log::info!("recording {}: its transcript starts again", rec.id.0);
                tried.push(rec.id.0);
                set_resumed(core, &tried)?;
                write_down(core.clone(), rec.id);
            }
            None if always && repaired.contains(&rec.id) => write_down(core.clone(), rec.id),
            None => {}
        }
    }
    Ok(())
}

/// A transcript that has ended may be resumed again another time.
pub fn transcript_ended(core: &Core, id: RecordingId) {
    let mut tried = resumed(core);
    if tried.contains(&id.0) {
        tried.retain(|t| *t != id.0);
        if let Err(e) = set_resumed(core, &tried) {
            log::warn!("recording {}: {e:#}", id.0);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rec(transcript: JobState) -> Recording {
        Recording {
            id: RecordingId(7),
            title: None,
            audio_path: "a.wav".into(),
            duration_ms: 0,
            channels: 2,
            sources: vec![],
            state: RecordingState::Recording,
            transcript,
            summary: JobState::Idle,
            summary_text: None,
            notes: None,
            created_at: "then".into(),
            updated_at: "then".into(),
            imported_from_v1: false,
        }
    }

    #[test]
    fn a_transcript_is_taken_up_once_and_then_given_up() {
        let running = rec(JobState::Running { progress: 0.4 });
        assert_eq!(after_closing(&running, &[]), Some(AfterClosing::Resume));
        assert_eq!(after_closing(&rec(JobState::Queued), &[3]), Some(AfterClosing::Resume));
        assert_eq!(after_closing(&running, &[3, 7]), Some(AfterClosing::GiveUp));
        for ended in [JobState::Idle, JobState::Done, JobState::Failed { error: "x".into() }] {
            assert_eq!(after_closing(&rec(ended), &[7]), None);
        }
    }

    #[test]
    fn the_row_says_why_a_recording_ended() {
        let mut r = rec(JobState::Idle);
        let state = RecordingState::OutOfSpace;
        ended(&mut r, &Finished { path: "b.wav".into(), duration_ms: 750_000, channels: 1, state });
        assert_eq!((r.state, r.duration_ms, r.channels), (state, 750_000, 1));
        assert_eq!(r.audio_path, std::path::PathBuf::from("b.wav"));
        assert_ne!(r.updated_at, "then");
    }
}
