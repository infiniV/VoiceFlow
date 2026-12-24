use crate::Store;
use crate::codec::{dec_or, enc, opt_u64_col, path_text, u64_col};
use anyhow::{Context, ensure};
use rusqlite::{Connection, OptionalExtension, Row, params};
use std::path::{Path, PathBuf};
use vf_core::{
    AppId, Delivery, DictationId, DictationRecord, HistoryQuery, Language, ModelId, Outcome, Page, Result, Retention,
    SentTo, Stats, remove_inside,
};

const COLS: &str = "id, created_at, app_id, raw, after_rules, after_llm, pasted, fin, edit_rate, audio_ms, stt_model, \
                    llm_model, t_stt_ms, t_tail_ms, t_rules_ms, t_llm_ms, t_paste_ms, delivery, saved, \
                    outcome, ended_at, audio_path IS NOT NULL, pauses, sent_to";

/// What retention may delete, given the cutoff day.
const PRUNABLE: &str = "julianday(created_at) < ?1 AND saved = 0 AND outcome IS NOT NULL";

/// How long a take's audio is kept.
const AUDIO_DAYS: u32 = 1;

/// A take at key down, before the first sample.
pub struct NewTake<'a> {
    pub uid: &'a str,
    /// Relative to the data folder.
    pub audio: &'a Path,
    pub language: &'a Language,
    pub record: &'a DictationRecord,
}

fn row_to_dictation(r: &Row<'_>) -> rusqlite::Result<DictationRecord> {
    Ok(DictationRecord {
        id: Some(DictationId(r.get(0)?)),
        created_at: r.get(1)?,
        app: r.get::<_, Option<String>>(2)?.map(AppId),
        raw: r.get(3)?,
        after_rules: r.get(4)?,
        after_llm: r.get(5)?,
        pasted: r.get(6)?,
        fin: r.get(7)?,
        edit_rate: r.get::<_, Option<f64>>(8)?.map(|v| v as f32),
        audio_ms: u64_col(r, 9)?,
        stt_model: ModelId(r.get(10)?),
        llm_model: r.get(11)?,
        t_stt_ms: u64_col(r, 12)?,
        t_tail_ms: u64_col(r, 13)?,
        t_rules_ms: u64_col(r, 14)?,
        t_llm_ms: opt_u64_col(r, 15)?,
        t_paste_ms: u64_col(r, 16)?,
        delivery: dec_or(r, 17, Delivery::Copied { reason: String::new() })?,
        saved: r.get(18)?,
        outcome: r.get::<_, Option<String>>(19)?.map(|o| {
            // One row a newer build wrote must not hide the whole list.
            serde_json::from_str(&o).unwrap_or_else(|_| Outcome::Failed { error: "unknown outcome".into() })
        }),
        ended_at: r.get(20)?,
        has_audio: r.get(21)?,
        // Times nobody can read are no reason to hide the text.
        pauses: r.get::<_, Option<String>>(22)?.and_then(|p| serde_json::from_str(&p).ok()).unwrap_or_default(),
        sent_to: r.get::<_, Option<String>>(23)?.and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default(),
    })
}

fn fts_query(search: &str) -> Option<String> {
    let terms: Vec<String> = search
        .split_whitespace()
        .filter(|t| t.chars().any(char::is_alphanumeric))
        .map(|t| format!("\"{}\"*", t.replace('"', "\"\"")))
        .collect();
    (!terms.is_empty()).then(|| terms.join(" "))
}

fn limit_of(q: &HistoryQuery) -> i64 {
    if q.limit == 0 { -1 } else { i64::from(q.limit) }
}

fn retention_cutoff(conn: &Connection, now: &str, days: u32) -> Result<f64> {
    let cutoff: Option<f64> = conn.query_row("SELECT julianday(?1) - ?2", params![now, days], |r| r.get(0))?;
    cutoff.ok_or_else(|| anyhow::anyhow!("unparseable timestamp '{now}'"))
}

fn sent_to(d: &DictationRecord) -> rusqlite::Result<Option<String>> {
    (d.sent_to != SentTo::Unknown).then(|| enc(&d.sent_to)).transpose()
}

pub(crate) fn insert_dictation(conn: &Connection, d: &DictationRecord, audio_path: Option<&Path>) -> Result<i64> {
    conn.execute(
        "INSERT INTO dictations (created_at, app_id, raw, after_rules, after_llm, pasted, fin, edit_rate, words, chars, \
         audio_path, audio_ms, stt_model, llm_model, t_stt_ms, t_tail_ms, t_rules_ms, t_llm_ms, t_paste_ms, delivery, saved, \
         outcome, ended_at, pauses, sent_to) \
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17, ?18, ?19, ?20, ?21, ?22, ?23, ?24, ?25)",
        params![
            d.created_at,
            d.app.as_ref().map(|a| a.0.as_str()),
            d.raw,
            d.after_rules,
            d.after_llm,
            d.pasted,
            d.fin,
            d.edit_rate.map(f64::from),
            d.pasted.split_whitespace().count() as i64,
            d.pasted.chars().count() as i64,
            audio_path.map(path_text),
            d.audio_ms as i64,
            d.stt_model.0,
            d.llm_model,
            d.t_stt_ms as i64,
            d.t_tail_ms as i64,
            d.t_rules_ms as i64,
            d.t_llm_ms.map(|v| v as i64),
            d.t_paste_ms as i64,
            enc(&d.delivery)?,
            d.saved,
            d.outcome.as_ref().map(enc).transpose()?,
            d.ended_at,
            enc(&d.pauses)?,
            sent_to(d)?,
        ],
    )?;
    Ok(conn.last_insert_rowid())
}

impl Store {
    /// Where a stored audio path points. Paths from before 2.0 are absolute, and `join` keeps those.
    pub(crate) fn audio_file(&self, stored: &str) -> PathBuf {
        match &self.root {
            Some(root) if !stored.is_empty() => root.join(stored),
            _ => stored.into(),
        }
    }

    /// The opposite of `audio_file`.
    pub(crate) fn stored_path(&self, path: &Path) -> String {
        let real = path.parent().and_then(|d| d.canonicalize().ok()).zip(path.file_name()).map(|(d, f)| d.join(f));
        let inside = self.root.as_ref().zip(real).and_then(|(root, p)| Some(p.strip_prefix(root).ok()?.to_path_buf()));
        path_text(inside.as_deref().unwrap_or(path))
    }

    /// Is this file really in the data folder?
    pub fn owns(&self, path: &Path) -> bool {
        self.root.as_ref().zip(path.canonicalize().ok()).is_some_and(|(root, p)| p.starts_with(root))
    }

    /// Deletes an audio file of ours and returns its path. A file outside the data folder (v1's, or behind a link) is
    /// left alone.
    pub(crate) fn remove_audio(&self, stored: &str) -> Result<Option<PathBuf>> {
        let Some(root) = self.root.as_ref().filter(|_| !stored.is_empty()) else { return Ok(None) };
        let path = root.join(stored);
        let gone = remove_inside(root, &path).with_context(|| format!("deleting {}", path.display()))?;
        Ok(gone.then_some(path))
    }

    /// Writes the row of a take that has just begun. It has no outcome until `finish_take`.
    pub fn begin_take(&self, t: &NewTake<'_>) -> Result<DictationId> {
        let mut conn = self.db();
        let tx = conn.transaction()?;
        let id = insert_dictation(&tx, &DictationRecord { outcome: None, ..t.record.clone() }, Some(t.audio))?;
        tx.execute(
            "UPDATE dictations SET uid = ?1, language = ?2 WHERE id = ?3",
            params![t.uid, enc(t.language)?, id],
        )?;
        tx.commit()?;
        Ok(DictationId(id))
    }

    /// Call it before the text is sent anywhere.
    pub fn set_sent_to(&self, id: DictationId, to: &SentTo) -> Result<()> {
        self.db().execute("UPDATE dictations SET sent_to = ?1 WHERE id = ?2", params![enc(to)?, id.0])?;
        Ok(())
    }

    /// Writes how the take `d.id` ended and what it said. The star is left as the user set it meanwhile.
    pub fn finish_take(&self, d: &DictationRecord) -> Result<()> {
        let id = d.id.ok_or_else(|| anyhow::anyhow!("a take needs its id to finish"))?;
        ensure!(d.outcome.is_some() && d.ended_at.is_some(), "take {} has no outcome", id.0);
        let n = self.db().execute(
            "UPDATE dictations SET raw = ?2, after_rules = ?3, after_llm = ?4, pasted = ?5, words = ?6, chars = ?7, \
             audio_ms = ?8, stt_model = ?9, llm_model = ?10, t_stt_ms = ?11, t_tail_ms = ?12, t_rules_ms = ?13, \
             t_llm_ms = ?14, t_paste_ms = ?15, delivery = ?16, outcome = ?17, ended_at = ?18, pauses = ?19, sent_to = ?20 \
             WHERE id = ?1",
            params![
                id.0,
                d.raw,
                d.after_rules,
                d.after_llm,
                d.pasted,
                d.pasted.split_whitespace().count() as i64,
                d.pasted.chars().count() as i64,
                d.audio_ms as i64,
                d.stt_model.0,
                d.llm_model,
                d.t_stt_ms as i64,
                d.t_tail_ms as i64,
                d.t_rules_ms as i64,
                d.t_llm_ms.map(|v| v as i64),
                d.t_paste_ms as i64,
                enc(&d.delivery)?,
                enc(&d.outcome)?,
                d.ended_at,
                enc(&d.pauses)?,
                sent_to(d)?,
            ],
        )?;
        ensure!(n == 1, "no dictation {}", id.0);
        Ok(())
    }

    /// Keeps how loud a take was from its start to its end: evenly spaced, 0 is -60 dBFS or less and 255 is 0 dBFS.
    pub fn set_levels(&self, id: DictationId, levels: &[u8]) -> Result<()> {
        self.db().execute("UPDATE dictations SET levels = ?1 WHERE id = ?2", params![levels, id.0])?;
        Ok(())
    }

    /// `None` for a row from before schema 4, or with no audio.
    pub fn levels(&self, id: DictationId) -> Result<Option<Vec<u8>>> {
        let levels: Option<Option<Vec<u8>>> =
            self.db().query_row("SELECT levels FROM dictations WHERE id = ?1", [id.0], |r| r.get(0)).optional()?;
        Ok(levels.flatten())
    }

    /// Rows whose take never ended: the app stopped during it.
    pub fn unfinished_takes(&self) -> Result<Vec<DictationRecord>> {
        let sql = format!("SELECT {COLS} FROM dictations WHERE outcome IS NULL ORDER BY id");
        let conn = self.db();
        let rows = conn.prepare(&sql)?.query_map([], row_to_dictation)?.collect::<rusqlite::Result<_>>()?;
        Ok(rows)
    }

    pub fn take_by_uid(&self, uid: &str) -> Result<Option<DictationRecord>> {
        let sql = format!("SELECT {COLS} FROM dictations WHERE uid = ?1");
        Ok(self.db().query_row(&sql, [uid], row_to_dictation).optional()?)
    }

    /// The language a take was spoken in, or `None` for rows from before 2.0.
    pub fn take_language(&self, id: DictationId) -> Result<Option<Language>> {
        let json: Option<String> = self
            .db()
            .query_row("SELECT language FROM dictations WHERE id = ?1", [id.0], |r| r.get(0))
            .optional()?
            .flatten();
        Ok(json.and_then(|j| serde_json::from_str(&j).ok()))
    }

    /// Deletes the audio of a dictation and keeps the row.
    pub fn drop_audio(&self, id: DictationId) -> Result<()> {
        if let Some(stored) = self.stored_audio(id)? {
            self.remove_audio(&stored)?;
            self.db().execute("UPDATE dictations SET audio_path = NULL WHERE id = ?1", [id.0])?;
        }
        Ok(())
    }

    /// Deletes the audio of unstarred takes that ended more than a day before `now`, and the rows that held nothing
    /// else. Rows without `ended_at` are from before 2.0 and keep theirs. Returns the deleted files.
    pub fn sweep_audio(&self, now: &str) -> Result<Vec<PathBuf>> {
        let old: Vec<(i64, String)> = {
            let conn = self.db();
            let cutoff = retention_cutoff(&conn, now, AUDIO_DAYS)?;
            let mut stmt = conn.prepare(
                "SELECT id, audio_path FROM dictations \
                 WHERE audio_path IS NOT NULL AND saved = 0 AND julianday(ended_at) < ?1",
            )?;
            stmt.query_map([cutoff], |r| Ok((r.get(0)?, r.get(1)?)))?.collect::<rusqlite::Result<_>>()?
        };
        let mut gone = Vec::new();
        for (id, stored) in old {
            match self.remove_audio(&stored) {
                Ok(file) => {
                    gone.extend(file);
                    self.db().execute("UPDATE dictations SET audio_path = NULL WHERE id = ?1", [id])?;
                }
                Err(e) => log::warn!("dictation {id} keeps its audio: {e:#}"),
            }
        }
        let conn = self.db();
        let cutoff = retention_cutoff(&conn, now, AUDIO_DAYS)?;
        conn.execute(
            "DELETE FROM dictations WHERE pasted = '' AND raw = '' AND audio_path IS NULL AND saved = 0 \
             AND julianday(ended_at) < ?1",
            [cutoff],
        )?;
        Ok(gone)
    }

    fn stored_audio(&self, id: DictationId) -> Result<Option<String>> {
        let path: Option<Option<String>> =
            self.db().query_row("SELECT audio_path FROM dictations WHERE id = ?1", [id.0], |r| r.get(0)).optional()?;
        Ok(path.flatten())
    }

    /// Inserts with a new id (`d.id` is ignored). `words` and `chars` are counted from `pasted`.
    pub fn insert_dictation(&self, d: &DictationRecord, audio_path: Option<&Path>) -> Result<DictationId> {
        insert_dictation(&self.db(), d, audio_path).map(DictationId)
    }

    pub fn dictation(&self, id: DictationId) -> Result<Option<DictationRecord>> {
        let sql = format!("SELECT {COLS} FROM dictations WHERE id = ?1");
        Ok(self.db().query_row(&sql, [id.0], row_to_dictation).optional()?)
    }

    pub fn dictation_audio(&self, id: DictationId) -> Result<Option<PathBuf>> {
        Ok(self.stored_audio(id)?.map(|p| self.audio_file(&p)))
    }

    /// The newest dictation that has text.
    pub fn last_dictation(&self) -> Result<Option<DictationRecord>> {
        let sql = format!("SELECT {COLS} FROM dictations WHERE pasted <> '' ORDER BY created_at DESC, id DESC LIMIT 1");
        Ok(self.db().query_row(&sql, [], row_to_dictation).optional()?)
    }

    /// Newest first; `search` runs FTS over pasted and fin (every word must match, as a prefix).
    /// `limit == 0` means no limit.
    pub fn list_dictations(&self, q: &HistoryQuery) -> Result<Page<DictationRecord>> {
        let conn = self.db();
        let search = q.search.as_deref().map(str::trim).filter(|s| !s.is_empty());
        let (limit, offset) = (limit_of(q), i64::from(q.offset));
        let Some(search) = search else {
            let total: i64 = conn.query_row("SELECT COUNT(*) FROM dictations", [], |r| r.get(0))?;
            let sql = format!("SELECT {COLS} FROM dictations ORDER BY created_at DESC, id DESC LIMIT ?1 OFFSET ?2");
            let items = conn
                .prepare_cached(&sql)?
                .query_map([limit, offset], row_to_dictation)?
                .collect::<rusqlite::Result<_>>()?;
            return Ok(Page { items, total: total as u64 });
        };
        let Some(m) = fts_query(search) else {
            return Ok(Page { items: Vec::new(), total: 0 });
        };
        let total: i64 =
            conn.query_row("SELECT COUNT(*) FROM dictations_fts WHERE dictations_fts MATCH ?1", [&m], |r| r.get(0))?;
        // `+id` keeps the planner on the created_at index, so a common term stops at the page instead of sorting
        // every match (R46).
        let sql = format!(
            "SELECT {COLS} FROM dictations WHERE +id IN (SELECT rowid FROM dictations_fts WHERE dictations_fts MATCH ?1) \
             ORDER BY created_at DESC, id DESC LIMIT ?2 OFFSET ?3"
        );
        let items = conn
            .prepare_cached(&sql)?
            .query_map(params![m, limit, offset], row_to_dictation)?
            .collect::<rusqlite::Result<_>>()?;
        Ok(Page { items, total: total as u64 })
    }

    pub fn set_fin(&self, id: DictationId, fin: &str, edit_rate: f32) -> Result<()> {
        let n = self.db().execute(
            "UPDATE dictations SET fin = ?1, edit_rate = ?2 WHERE id = ?3",
            params![fin, f64::from(edit_rate), id.0],
        )?;
        ensure!(n == 1, "no dictation {}", id.0);
        Ok(())
    }

    /// Deletes the row, its corrections and its audio file. The file goes first: one left behind without a row would
    /// come back as a recovered take.
    pub fn delete_dictation(&self, id: DictationId) -> Result<()> {
        if let Some(stored) = self.stored_audio(id)? {
            self.remove_audio(&stored)?;
        }
        self.db().execute("DELETE FROM dictations WHERE id = ?1", [id.0])?;
        Ok(())
    }

    /// Deletes unsaved rows older than the retention window relative to `now` (RFC 3339) and their audio files,
    /// and returns the deleted files. Saved (starred) rows and takes still running are never pruned.
    pub fn apply_retention(&self, retention: Retention, now: &str) -> Result<Vec<PathBuf>> {
        let Some(days) = retention.days() else { return Ok(Vec::new()) };
        let old: Vec<(i64, Option<String>)> = {
            let conn = self.db();
            let cutoff = retention_cutoff(&conn, now, days)?;
            let mut stmt = conn.prepare(&format!("SELECT id, audio_path FROM dictations WHERE {PRUNABLE}"))?;
            stmt.query_map([cutoff], |r| Ok((r.get(0)?, r.get(1)?)))?.collect::<rusqlite::Result<_>>()?
        };
        let (mut files, mut ids) = (Vec::new(), Vec::new());
        for (id, stored) in old {
            match stored.map_or(Ok(None), |p| self.remove_audio(&p)) {
                Ok(file) => {
                    files.extend(file);
                    ids.push(id);
                }
                Err(e) => log::warn!("dictation {id} stays: {e:#}"),
            }
        }
        let mut conn = self.db();
        let tx = conn.transaction()?;
        for id in ids {
            tx.execute("DELETE FROM dictations WHERE id = ?1", [id])?;
        }
        tx.commit()?;
        Ok(files)
    }

    /// How many rows `apply_retention(retention, now)` would delete.
    pub fn retention_preview(&self, retention: Retention, now: &str) -> Result<u32> {
        let Some(days) = retention.days() else { return Ok(0) };
        let conn = self.db();
        let cutoff = retention_cutoff(&conn, now, days)?;
        let n: i64 =
            conn.query_row(&format!("SELECT COUNT(*) FROM dictations WHERE {PRUNABLE}"), [cutoff], |r| r.get(0))?;
        Ok(n as u32)
    }

    pub fn set_saved(&self, id: DictationId, saved: bool) -> Result<()> {
        let n = self.db().execute("UPDATE dictations SET saved = ?1 WHERE id = ?2", params![saved, id.0])?;
        ensure!(n == 1, "no dictation {}", id.0);
        Ok(())
    }

    /// Counts dictations with text. `words_today` is the user's own calendar day that contains the UTC timestamp `now`.
    pub fn stats(&self, now: &str) -> Result<Stats> {
        let conn = self.db();
        let (dictations, words, audio_ms, words_today): (i64, i64, i64, i64) = conn.query_row(
            "SELECT COUNT(*), COALESCE(SUM(words), 0), COALESCE(SUM(audio_ms), 0), \
             COALESCE(SUM(CASE WHEN date(created_at, 'localtime') = date(?1, 'localtime') THEN words END), 0) FROM dictations \
             WHERE pasted <> ''",
            [now],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
        )?;
        let mut tails: Vec<i64> = conn
            .prepare(
                "SELECT t_tail_ms + t_rules_ms + t_paste_ms FROM \
                 (SELECT t_tail_ms, t_rules_ms, t_paste_ms FROM dictations \
                  WHERE outcome = '\"Delivered\"' ORDER BY created_at DESC, id DESC LIMIT 100) \
                 WHERE t_tail_ms IS NOT NULL AND t_rules_ms IS NOT NULL AND t_paste_ms IS NOT NULL",
            )?
            .query_map([], |r| r.get(0))?
            .collect::<rusqlite::Result<_>>()?;
        tails.sort_unstable();
        let p50 = match tails.len() {
            0 => None,
            n if n % 2 == 1 => Some(tails[n / 2]),
            n => Some((tails[n / 2 - 1] + tails[n / 2]) / 2),
        };
        Ok(Stats {
            dictations: dictations as u64,
            words: words as u64,
            audio_ms: audio_ms as u64,
            words_today: words_today as u64,
            release_to_paste_p50_ms: p50.map(|v| v.max(0) as u64),
        })
    }

    /// Edit rates of the last `n` dictations that have a `fin`, newest first.
    pub fn recent_edit_rates(&self, n: u32) -> Result<Vec<f32>> {
        let conn = self.db();
        let mut stmt = conn.prepare_cached(
            "SELECT edit_rate FROM dictations WHERE fin IS NOT NULL AND edit_rate IS NOT NULL \
             ORDER BY created_at DESC, id DESC LIMIT ?1",
        )?;
        let rates = stmt.query_map([n], |r| r.get::<_, f64>(0).map(|v| v as f32))?.collect::<rusqlite::Result<_>>()?;
        Ok(rates)
    }
}

#[cfg(test)]
mod tests {
    use super::fts_query;

    #[test]
    fn fts_query_quotes_every_token_and_drops_punctuation() {
        assert_eq!(fts_query("hello wor"), Some("\"hello\"* \"wor\"*".into()));
        assert_eq!(fts_query("say \"hi\" - now"), Some("\"say\"* \"\"\"hi\"\"\"* \"now\"*".into()));
        assert_eq!(fts_query("  -- ?? "), None);
        assert_eq!(fts_query("OR NOT"), Some("\"OR\"* \"NOT\"*".into()));
    }
}
