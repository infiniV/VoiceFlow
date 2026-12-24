use crate::Store;
use crate::codec::{dec_or, enc, u64_col};
use anyhow::ensure;
use rusqlite::{Connection, OptionalExtension, Row, params};
use std::path::PathBuf;
use vf_core::{JobState, MeetingSegment, Recording, RecordingId, RecordingState, Result, Speaker};

const COLS: &str = "id, title, audio_path, duration_ms, channels, sources, state, transcript_state, summary_state, \
                    summary, notes, created_at, updated_at, imported_from_v1";

fn row_to_recording(r: &Row<'_>) -> rusqlite::Result<Recording> {
    Ok(Recording {
        id: RecordingId(r.get(0)?),
        title: r.get(1)?,
        audio_path: PathBuf::from(r.get::<_, String>(2)?),
        duration_ms: u64_col(r, 3)?,
        channels: r.get(4)?,
        sources: dec_or(r, 5, Vec::<serde_json::Value>::new())?
            .into_iter()
            .filter_map(|s| serde_json::from_value(s).ok())
            .collect(),
        state: dec_or(r, 6, RecordingState::Finished)?,
        transcript: dec_or(r, 7, JobState::Idle)?,
        summary: dec_or(r, 8, JobState::Idle)?,
        summary_text: r.get(9)?,
        notes: r.get(10)?,
        created_at: r.get(11)?,
        updated_at: r.get(12)?,
        imported_from_v1: r.get(13)?,
    })
}

pub(crate) fn insert_segments(conn: &Connection, id: i64, segs: &[MeetingSegment]) -> Result<()> {
    let mut stmt = conn.prepare_cached(
        "INSERT INTO recording_segments (recording_id, start_ms, end_ms, speaker, text) VALUES (?1, ?2, ?3, ?4, ?5)",
    )?;
    for s in segs {
        stmt.execute(params![id, s.start_ms as i64, s.end_ms as i64, enc(&s.speaker)?, s.text])?;
    }
    Ok(())
}

impl Store {
    /// Inserts with a new id (the given id is ignored) and returns it.
    pub fn insert_recording(&self, r: &Recording) -> Result<RecordingId> {
        let conn = self.db();
        conn.execute(
            "INSERT INTO recordings (title, audio_path, duration_ms, channels, sources, state, transcript_state, \
             summary_state, summary, notes, created_at, updated_at, imported_from_v1) \
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13)",
            params![
                r.title,
                self.stored_path(&r.audio_path),
                r.duration_ms as i64,
                r.channels,
                enc(&r.sources)?,
                enc(&r.state)?,
                enc(&r.transcript)?,
                enc(&r.summary)?,
                r.summary_text,
                r.notes,
                r.created_at,
                r.updated_at,
                r.imported_from_v1,
            ],
        )?;
        Ok(RecordingId(conn.last_insert_rowid()))
    }

    /// Writes every `Recording` field; columns the type does not carry (language, models, tags) are kept.
    pub fn update_recording(&self, r: &Recording) -> Result<()> {
        let n = self.db().execute(
            "UPDATE recordings SET title = ?1, audio_path = ?2, duration_ms = ?3, channels = ?4, sources = ?5, \
             state = ?6, transcript_state = ?7, summary_state = ?8, summary = ?9, notes = ?10, created_at = ?11, \
             updated_at = ?12, imported_from_v1 = ?13 WHERE id = ?14",
            params![
                r.title,
                self.stored_path(&r.audio_path),
                r.duration_ms as i64,
                r.channels,
                enc(&r.sources)?,
                enc(&r.state)?,
                enc(&r.transcript)?,
                enc(&r.summary)?,
                r.summary_text,
                r.notes,
                r.created_at,
                r.updated_at,
                r.imported_from_v1,
                r.id.0,
            ],
        )?;
        ensure!(n == 1, "no recording {}", r.id.0);
        Ok(())
    }

    pub fn recording(&self, id: RecordingId) -> Result<Option<Recording>> {
        let sql = format!("SELECT {COLS} FROM recordings WHERE id = ?1");
        let row = self.db().query_row(&sql, [id.0], row_to_recording).optional()?;
        Ok(row.map(|r| self.placed(r)))
    }

    /// Newest first.
    pub fn recordings(&self) -> Result<Vec<Recording>> {
        let conn = self.db();
        let mut stmt =
            conn.prepare_cached(&format!("SELECT {COLS} FROM recordings ORDER BY created_at DESC, id DESC"))?;
        let rows = stmt.query_map([], row_to_recording)?.map(|r| r.map(|r| self.placed(r)));
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// The path in the row is relative to the data folder when the file is in it, so a moved or copied folder keeps
    /// working.
    fn placed(&self, mut r: Recording) -> Recording {
        r.audio_path = self.audio_file(&r.audio_path.to_string_lossy());
        r
    }

    /// Deletes the row, its segments and its audio file, if that is ours.
    pub fn delete_recording(&self, id: RecordingId) -> Result<()> {
        if let Some(r) = self.recording(id)? {
            self.remove_audio(&r.audio_path.to_string_lossy())?;
        }
        self.db().execute("DELETE FROM recordings WHERE id = ?1", [id.0])?;
        Ok(())
    }

    /// Replaces every segment of the recording.
    pub fn set_segments(&self, id: RecordingId, segs: &[MeetingSegment]) -> Result<()> {
        let mut conn = self.db();
        let tx = conn.transaction()?;
        tx.execute("DELETE FROM recording_segments WHERE recording_id = ?1", [id.0])?;
        insert_segments(&tx, id.0, segs)?;
        tx.commit()?;
        Ok(())
    }

    /// In time order.
    pub fn segments(&self, id: RecordingId) -> Result<Vec<MeetingSegment>> {
        let conn = self.db();
        let mut stmt = conn.prepare_cached(
            "SELECT start_ms, end_ms, speaker, text FROM recording_segments WHERE recording_id = ?1 \
             ORDER BY start_ms, id",
        )?;
        let rows = stmt
            .query_map([id.0], |r| {
                Ok(MeetingSegment {
                    start_ms: u64_col(r, 0)?,
                    end_ms: u64_col(r, 1)?,
                    speaker: dec_or(r, 2, Speaker::Unknown)?,
                    text: r.get(3)?,
                })
            })?
            .collect::<rusqlite::Result<_>>()?;
        Ok(rows)
    }
}
