use crate::Store;
use crate::codec::{dec, enc};
use anyhow::ensure;
use rusqlite::{Row, params};
use vf_core::{
    CorrectionEvent, DictationId, DictionaryEntry, EntryId, EntryStatus, Provider, ProviderId, ReplacementRule, Result,
};

const ENTRY_COLS: &str = "id, term, heard_as, kind, expansion, apps, source, status, stt_bias, case_sensitive, hits, \
                          misses, created_at, last_used_at";

fn row_to_entry(r: &Row<'_>) -> rusqlite::Result<DictionaryEntry> {
    Ok(DictionaryEntry {
        id: EntryId(r.get(0)?),
        term: r.get(1)?,
        heard_as: dec(r, 2)?,
        kind: dec(r, 3)?,
        expansion: r.get(4)?,
        apps: dec(r, 5)?,
        source: dec(r, 6)?,
        status: dec(r, 7)?,
        stt_bias: r.get(8)?,
        case_sensitive: r.get(9)?,
        hits: r.get(10)?,
        misses: r.get(11)?,
        created_at: r.get(12)?,
        last_used_at: r.get(13)?,
    })
}

const RULE_COLS: &str = "id, entry_id, pattern, mode, replace, apps, priority, phase, status, hit_count, last_hit_at";

fn row_to_rule(r: &Row<'_>) -> rusqlite::Result<ReplacementRule> {
    Ok(ReplacementRule {
        id: r.get(0)?,
        entry: r.get::<_, Option<i64>>(1)?.map(EntryId),
        pattern: r.get(2)?,
        mode: dec(r, 3)?,
        replace: r.get(4)?,
        apps: dec(r, 5)?,
        priority: r.get(6)?,
        phase: dec(r, 7)?,
        status: dec(r, 8)?,
        hit_count: r.get(9)?,
        last_hit_at: r.get(10)?,
    })
}

fn row_to_correction(r: &Row<'_>) -> rusqlite::Result<CorrectionEvent> {
    Ok(CorrectionEvent {
        dictation: DictationId(r.get::<_, Option<i64>>(0)?.unwrap_or(0)),
        via: dec(r, 1)?,
        pasted: r.get(2)?,
        fin: r.get(3)?,
        ops: dec(r, 4)?,
        edit_distance_words: r.get(5)?,
        edit_rate: r.get::<_, f64>(6)? as f32,
        stage: dec(r, 7)?,
        created_at: r.get(8)?,
    })
}

fn row_to_provider(r: &Row<'_>) -> rusqlite::Result<Provider> {
    Ok(Provider {
        id: ProviderId(r.get(0)?),
        kind: dec(r, 1)?,
        name: r.get(2)?,
        base_url: r.get(3)?,
        default_model: r.get(4)?,
    })
}

pub(crate) fn upsert_provider(conn: &rusqlite::Connection, p: &Provider) -> Result<()> {
    conn.execute(
        "INSERT INTO providers (id, kind, name, base_url, default_model) VALUES (?1, ?2, ?3, ?4, ?5) \
         ON CONFLICT(id) DO UPDATE SET kind = excluded.kind, name = excluded.name, base_url = excluded.base_url, \
         default_model = excluded.default_model",
        params![p.id.0, enc(&p.kind)?, p.name, p.base_url, p.default_model],
    )?;
    Ok(())
}

impl Store {
    pub fn dictionary(&self) -> Result<Vec<DictionaryEntry>> {
        let conn = self.db();
        let mut stmt = conn.prepare_cached(&format!("SELECT {ENTRY_COLS} FROM dictionary ORDER BY id"))?;
        let rows = stmt.query_map([], row_to_entry)?.collect::<rusqlite::Result<_>>()?;
        Ok(rows)
    }

    /// Inserts when `id` is 0, else updates. Returns the id.
    pub fn upsert_entry(&self, e: &DictionaryEntry) -> Result<EntryId> {
        let conn = self.db();
        let values = params![
            e.term,
            enc(&e.heard_as)?,
            enc(&e.kind)?,
            e.expansion,
            enc(&e.apps)?,
            enc(&e.source)?,
            enc(&e.status)?,
            e.stt_bias,
            e.case_sensitive,
            e.hits,
            e.misses,
            e.created_at,
            e.last_used_at,
            e.id.0,
        ];
        if e.id.0 == 0 {
            conn.execute(
                "INSERT INTO dictionary (term, heard_as, kind, expansion, apps, source, status, stt_bias, \
                 case_sensitive, hits, misses, created_at, last_used_at) \
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13)",
                &values[..13],
            )?;
            return Ok(EntryId(conn.last_insert_rowid()));
        }
        let n = conn.execute(
            "UPDATE dictionary SET term = ?1, heard_as = ?2, kind = ?3, expansion = ?4, apps = ?5, source = ?6, \
             status = ?7, stt_bias = ?8, case_sensitive = ?9, hits = ?10, misses = ?11, created_at = ?12, \
             last_used_at = ?13 WHERE id = ?14",
            values,
        )?;
        ensure!(n == 1, "no dictionary entry {}", e.id.0);
        Ok(e.id)
    }

    pub fn set_entry_status(&self, id: EntryId, status: EntryStatus) -> Result<()> {
        let n = self.db().execute("UPDATE dictionary SET status = ?1 WHERE id = ?2", params![enc(&status)?, id.0])?;
        ensure!(n == 1, "no dictionary entry {}", id.0);
        Ok(())
    }

    /// Deletes the entry and the rules made from it.
    pub fn delete_entry(&self, id: EntryId) -> Result<()> {
        self.db().execute("DELETE FROM dictionary WHERE id = ?1", [id.0])?;
        Ok(())
    }

    /// Highest priority first, then oldest first.
    pub fn rules(&self) -> Result<Vec<ReplacementRule>> {
        let conn = self.db();
        let mut stmt = conn.prepare_cached(&format!("SELECT {RULE_COLS} FROM rules ORDER BY priority DESC, id"))?;
        let rows = stmt.query_map([], row_to_rule)?.collect::<rusqlite::Result<_>>()?;
        Ok(rows)
    }

    /// Inserts when `id` is 0, else updates. Returns the id.
    pub fn upsert_rule(&self, r: &ReplacementRule) -> Result<i64> {
        let conn = self.db();
        let values = params![
            r.entry.map(|e| e.0),
            r.pattern,
            enc(&r.mode)?,
            r.replace,
            enc(&r.apps)?,
            r.priority,
            enc(&r.phase)?,
            enc(&r.status)?,
            r.hit_count,
            r.last_hit_at,
            r.id,
        ];
        if r.id == 0 {
            conn.execute(
                "INSERT INTO rules (entry_id, pattern, mode, replace, apps, priority, phase, status, hit_count, \
                 last_hit_at) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
                &values[..10],
            )?;
            return Ok(conn.last_insert_rowid());
        }
        let n = conn.execute(
            "UPDATE rules SET entry_id = ?1, pattern = ?2, mode = ?3, replace = ?4, apps = ?5, priority = ?6, \
             phase = ?7, status = ?8, hit_count = ?9, last_hit_at = ?10 WHERE id = ?11",
            values,
        )?;
        ensure!(n == 1, "no rule {}", r.id);
        Ok(r.id)
    }

    pub fn record_rule_hits(&self, ids: &[i64], now: &str) -> Result<()> {
        let mut conn = self.db();
        let tx = conn.transaction()?;
        {
            let mut stmt =
                tx.prepare_cached("UPDATE rules SET hit_count = hit_count + 1, last_hit_at = ?1 WHERE id = ?2")?;
            for id in ids {
                stmt.execute(params![now, id])?;
            }
        }
        tx.commit()?;
        Ok(())
    }

    pub fn insert_correction(&self, c: &CorrectionEvent) -> Result<i64> {
        let conn = self.db();
        conn.execute(
            "INSERT INTO corrections (dictation_id, via, pasted, fin, ops, edit_distance_words, edit_rate, stage, \
             created_at) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
            params![
                c.dictation.0,
                enc(&c.via)?,
                c.pasted,
                c.fin,
                enc(&c.ops)?,
                c.edit_distance_words,
                f64::from(c.edit_rate),
                enc(&c.stage)?,
                c.created_at,
            ],
        )?;
        Ok(conn.last_insert_rowid())
    }

    /// Newest first.
    pub fn corrections(&self, limit: u32) -> Result<Vec<CorrectionEvent>> {
        let conn = self.db();
        let mut stmt = conn.prepare_cached(
            "SELECT dictation_id, via, pasted, fin, ops, edit_distance_words, edit_rate, stage, created_at \
             FROM corrections ORDER BY id DESC LIMIT ?1",
        )?;
        let rows = stmt.query_map([limit], row_to_correction)?.collect::<rusqlite::Result<_>>()?;
        Ok(rows)
    }

    pub fn providers(&self) -> Result<Vec<Provider>> {
        let conn = self.db();
        let mut stmt =
            conn.prepare_cached("SELECT id, kind, name, base_url, default_model FROM providers ORDER BY id")?;
        let rows = stmt.query_map([], row_to_provider)?.collect::<rusqlite::Result<_>>()?;
        Ok(rows)
    }

    pub fn upsert_provider(&self, p: &Provider) -> Result<()> {
        upsert_provider(&self.db(), p)
    }

    pub fn delete_provider(&self, id: &ProviderId) -> Result<()> {
        self.db().execute("DELETE FROM providers WHERE id = ?1", [&id.0])?;
        Ok(())
    }
}
