//! Takes: everything between a talk key going down and one row in history with one outcome.
//!
//! The audio file and the row exist before the user is told the app listens, and only [`recover::sweep`] and the user
//! delete them. What a take does next is decided by the pure `vf_core::Machine`; [`actor`] is its only caller.

mod actor;
mod audio;
mod cues;
mod decode;
mod mic;
pub mod recover;

pub use actor::spawn;
pub use decode::{Redo, Retry, retry};
pub use mic::mics;

use crate::core::{Core, now_iso};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Instant;
use tauri_specta::Event as _;
use vf_core::{
    AppId, Decode, Delivery, DictationRecord, Empty, Event, Kept, ModelId, Outcome, Paths, SAMPLE_RATE, SentTo,
    SessionId, SttResult,
};

/// What the actor hears: machine events as they are, and finished work that also carries data for the row.
pub enum Msg {
    Event(Event),
    /// The key came up a moment ago and the last sound is in.
    TailOver(SessionId),
    /// The start sound can play without being taken for a first word.
    StartSound(SessionId),
    Decoded {
        s: SessionId,
        how: Decode,
        at: Instant,
        result: anyhow::Result<SttResult>,
    },
    Polished {
        s: SessionId,
        result: anyhow::Result<decode::Polished>,
    },
    Landed {
        s: SessionId,
        took_ms: u64,
        result: anyhow::Result<Delivery>,
    },
}

impl From<Event> for Msg {
    fn from(e: Event) -> Msg {
        Msg::Event(e)
    }
}

/// The audio file of a take, relative to the data folder.
fn audio_path(paths: &Paths, uid: &str) -> PathBuf {
    let dir = paths.takes.strip_prefix(&paths.data_dir).unwrap_or(&paths.takes);
    dir.join(format!("{uid}.wav"))
}

fn samples_ms(samples: u64) -> u64 {
    samples * 1000 / u64::from(SAMPLE_RATE)
}

fn blank_row(created_at: String, app: Option<AppId>, model: ModelId) -> DictationRecord {
    DictationRecord {
        id: None,
        created_at,
        app,
        raw: String::new(),
        after_rules: String::new(),
        after_llm: None,
        pasted: String::new(),
        fin: None,
        edit_rate: None,
        audio_ms: 0,
        stt_model: model,
        llm_model: None,
        t_stt_ms: 0,
        t_tail_ms: 0,
        t_rules_ms: 0,
        t_llm_ms: None,
        t_paste_ms: 0,
        delivery: Delivery::Copied { reason: "not delivered".into() },
        saved: false,
        outcome: None,
        ended_at: None,
        has_audio: true,
        pauses: Vec::new(),
        sent_to: SentTo::Nobody,
    }
}

/// Writes how a take ended and tells the windows. `audio` is the file to name if the row could not be made at key down.
fn finish_row(core: &Core, row: &mut DictationRecord, outcome: Outcome, audio: &Path) {
    row.ended_at = Some(now_iso());
    row.outcome = Some(outcome.clone());
    let saved = match row.id {
        Some(_) => core.store.finish_take(row),
        None => core.store.insert_dictation(row, Some(audio)).map(|id| row.id = Some(id)),
    };
    if let Err(e) = saved {
        // The file stays, and the next start finds it.
        log::error!("saving a dictation: {e:#}");
    }
    let notice = notice(&outcome).map(str::to_string);
    crate::events::TakeEvent { id: row.id, outcome, notice }.emit(&core.app).ok();
}

/// What to tell the user when a take ended with nothing pasted.
fn notice(outcome: &Outcome) -> Option<&'static str> {
    Some(match outcome {
        Outcome::Kept { why } => match why {
            Kept::Quiet => "Stopped after a long silence. The text is in history.",
            Kept::TimeLimit => "Stopped after 30 minutes. The text is in history.",
            Kept::MicLost => "The microphone went away. The text is in history.",
            Kept::DiskError => "Could not save more audio. The text is in history.",
            Kept::Restart => "Recovered a dictation. The text is in history.",
            Kept::Retry => return None,
        },
        Outcome::Empty { why: Empty::NoSpeech } => "Nothing heard",
        Outcome::Empty { why: Empty::DeadMic } => "No sound from the microphone. Is it muted?",
        Outcome::Empty { why: Empty::MissedSpeech } => "Couldn't make that out. Try again from history.",
        Outcome::Failed { .. } => "Dictation failed. Try again from history.",
        Outcome::Delivered | Outcome::Cancelled | Outcome::TooShort => return None,
    })
}

/// Runs `job` once the take's audio file is closed: Windows does not delete an open file.
fn when_closed(core: &Arc<Core>, closed: tokio::sync::watch::Receiver<bool>, job: impl FnOnce(&Core) + Send + 'static) {
    let core = core.clone();
    tauri::async_runtime::spawn(async move {
        audio::wait_closed(closed).await;
        job(&core);
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_takes_audio_path_is_relative_to_the_data_folder() {
        let paths = Paths::under(PathBuf::from("/data/vf"));
        assert_eq!(audio_path(&paths, "abc"), Path::new("takes").join("abc.wav"));
    }

    #[test]
    fn every_ending_that_pastes_nothing_says_so_except_the_users_own_cancel() {
        for why in [Kept::Quiet, Kept::TimeLimit, Kept::MicLost, Kept::DiskError, Kept::Restart] {
            assert!(notice(&Outcome::Kept { why }).is_some_and(|n| n.contains("in history")), "{why:?}");
        }
        let empty = [Empty::NoSpeech, Empty::DeadMic, Empty::MissedSpeech].map(|why| notice(&Outcome::Empty { why }));
        assert!(empty.iter().all(Option::is_some));
        assert!(empty[0] != empty[1] && empty[1] != empty[2] && empty[0] != empty[2]);
        assert!(notice(&Outcome::Failed { error: "x".into() }).is_some());
        assert!(notice(&Outcome::Cancelled).is_none() && notice(&Outcome::Delivered).is_none());
    }
}
