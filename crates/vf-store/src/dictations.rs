use crate::Store;
use crate::codec::{dec, enc, opt_u64_col, path_text, u64_col};
use anyhow::ensure;
use rusqlite::{Connection, OptionalExtension, Row, params};
use std::path::{Path, PathBuf};
use vf_core::{AppId, DictationId, DictationRecord, HistoryQuery, ModelId, Page, Result, Retention, Stats};

const COLS: &str = "id, created_at, app_id, raw, after_rules, after_llm, pasted, fin, edit_rate, audio_ms, stt_model, \
                    llm_model, t_stt_ms, t_tail_ms, t_rules_ms, t_llm_ms, t_paste_ms, delivery, saved";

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
        delivery: dec(r, 17)?,
        saved: r.get(18)?,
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

fn remove_audio(paths: &[PathBuf]) {
    for p in paths {
        match std::fs::remove_file(p) {
            Ok(()) => {}
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => log::warn!("could not delete dictation audio {}: {e}", p.display()),
        }
    }
}

pub(crate) fn insert_dictation(conn: &Connection, d: &DictationRecord, audio_path: Option<&Path>) -> Result<i64> {
    conn.execute(
        "INSERT INTO dictations (created_at, app_id, raw, after_rules, after_llm, pasted, fin, edit_rate, words, chars, \
         audio_path, audio_ms, stt_model, llm_model, t_stt_ms, t_tail_ms, t_rules_ms, t_llm_ms, t_paste_ms, delivery, saved) \
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17, ?18, ?19, ?20, ?21)",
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
        ],
    )?;
    Ok(conn.last_insert_rowid())
}

impl Store {
    /// Inserts with a new id (`d.id` is ignored). `words` and `chars` are counted from `pasted`.
    pub fn insert_dictation(&self, d: &DictationRecord, audio_path: Option<&Path>) -> Result<DictationId> {
        insert_dictation(&self.db(), d, audio_path).map(DictationId)
    }

    pub fn dictation(&self, id: DictationId) -> Result<Option<DictationRecord>> {
        let sql = format!("SELECT {COLS} FROM dictations WHERE id = ?1");
        Ok(self.db().query_row(&sql, [id.0], row_to_dictation).optional()?)
    }

    pub fn dictation_audio(&self, id: DictationId) -> Result<Option<PathBuf>> {
        let path: Option<Option<String>> =
            self.db().query_row("SELECT audio_path FROM dictations WHERE id = ?1", [id.0], |r| r.get(0)).optional()?;
        Ok(path.flatten().map(PathBuf::from))
    }

    pub fn last_dictation(&self) -> Result<Option<DictationRecord>> {
        let sql = format!("SELECT {COLS} FROM dictations ORDER BY created_at DESC, id DESC LIMIT 1");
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

    /// Deletes the row, its corrections and its audio file.
    pub fn delete_dictation(&self, id: DictationId) -> Result<()> {
        let audio: Option<String> = self
            .db()
            .query_row("DELETE FROM dictations WHERE id = ?1 RETURNING audio_path", [id.0], |r| r.get(0))
            .optional()?
            .flatten();
        remove_audio(&audio.into_iter().map(PathBuf::from).collect::<Vec<_>>());
        Ok(())
    }

    /// Deletes unsaved rows older than the retention window relative to `now` (RFC 3339) and their audio files,
    /// and returns those audio paths. Saved (starred) rows are never pruned.
    pub fn apply_retention(&self, retention: Retention, now: &str) -> Result<Vec<PathBuf>> {
        let Some(days) = retention.days() else { return Ok(Vec::new()) };
        let paths: Vec<PathBuf> = {
            let conn = self.db();
            let cutoff = retention_cutoff(&conn, now, days)?;
            let mut stmt = conn.prepare(
                "DELETE FROM dictations WHERE julianday(created_at) < ?1 AND saved = 0 RETURNING audio_path",
            )?;
            let rows = stmt.query_map([cutoff], |r| r.get::<_, Option<String>>(0))?;
            rows.filter_map(|r| r.transpose()).map(|r| r.map(PathBuf::from)).collect::<rusqlite::Result<_>>()?
        };
        remove_audio(&paths);
        Ok(paths)
    }

    /// How many rows `apply_retention(retention, now)` would delete.
    pub fn retention_preview(&self, retention: Retention, now: &str) -> Result<u32> {
        let Some(days) = retention.days() else { return Ok(0) };
        let conn = self.db();
        let cutoff = retention_cutoff(&conn, now, days)?;
        let n: i64 = conn.query_row(
            "SELECT COUNT(*) FROM dictations WHERE julianday(created_at) < ?1 AND saved = 0",
            [cutoff],
            |r| r.get(0),
        )?;
        Ok(n as u32)
    }

    pub fn set_saved(&self, id: DictationId, saved: bool) -> Result<()> {
        let n = self.db().execute("UPDATE dictations SET saved = ?1 WHERE id = ?2", params![saved, id.0])?;
        ensure!(n == 1, "no dictation {}", id.0);
        Ok(())
    }

    /// `today` is a date (`YYYY-MM-DD`) or a timestamp whose first ten characters are one; it is compared with the
    /// date prefix of `created_at`.
    pub fn stats(&self, today: &str) -> Result<Stats> {
        let conn = self.db();
        let (dictations, words, audio_ms, words_today): (i64, i64, i64, i64) = conn.query_row(
            "SELECT COUNT(*), COALESCE(SUM(words), 0), COALESCE(SUM(audio_ms), 0), \
             COALESCE(SUM(CASE WHEN substr(created_at, 1, 10) = substr(?1, 1, 10) THEN words END), 0) FROM dictations",
            [today],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
        )?;
        let mut tails: Vec<i64> = conn
            .prepare(
                "SELECT t_tail_ms + t_rules_ms + t_paste_ms FROM \
                 (SELECT t_tail_ms, t_rules_ms, t_paste_ms FROM dictations ORDER BY created_at DESC, id DESC LIMIT 100) \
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
