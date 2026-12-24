use crate::Store;
use crate::codec::{dec, enc};
use anyhow::{Context, bail, ensure};
use rusqlite::{Connection, OptionalExtension, Row, params};
use std::collections::HashSet;
use vf_core::{
    CorrectionEvent, DictationId, DictionaryEntry, EntryId, EntryKind, EntrySource, EntryStatus, MatchMode, Provider,
    ProviderId, ReplacementRule, Result, RulePhase, Suggestion,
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

fn put_entry(conn: &Connection, e: &DictionaryEntry) -> Result<EntryId> {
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

fn put_rule(conn: &Connection, r: &ReplacementRule) -> Result<i64> {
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

fn entry(conn: &Connection, id: EntryId) -> Result<DictionaryEntry> {
    conn.query_row(&format!("SELECT {ENTRY_COLS} FROM dictionary WHERE id = ?1"), [id.0], row_to_entry)
        .optional()?
        .with_context(|| format!("no dictionary entry {}", id.0))
}

fn entry_rules(conn: &Connection, id: EntryId) -> Result<Vec<ReplacementRule>> {
    let mut stmt = conn.prepare_cached(&format!("SELECT {RULE_COLS} FROM rules WHERE entry_id = ?1 ORDER BY id"))?;
    let rows = stmt.query_map([id.0], row_to_rule)?.collect::<rusqlite::Result<_>>()?;
    Ok(rows)
}

fn open_suggestions(conn: &Connection) -> Result<Vec<Suggestion>> {
    let mut stmt = conn.prepare_cached(
        "SELECT r.id, d.id, r.pattern, d.term FROM rules r JOIN dictionary d ON d.id = r.entry_id \
         WHERE r.status = ?1 ORDER BY r.id DESC",
    )?;
    let rows = stmt
        .query_map([enc(&EntryStatus::Candidate)?], |r| {
            Ok(Suggestion { id: r.get(0)?, entry: EntryId(r.get(1)?), heard: r.get(2)?, term: r.get(3)? })
        })?
        .collect::<rusqlite::Result<_>>()?;
    Ok(rows)
}

/// Two heard forms with the same key are the same form.
fn form_key(e: &DictionaryEntry, heard: &str) -> String {
    if e.case_sensitive { heard.to_string() } else { heard.to_lowercase() }
}

fn hears(e: &DictionaryEntry, heard: &str) -> bool {
    e.heard_as.iter().any(|h| form_key(e, h) == form_key(e, heard))
}

/// What a rule takes from its entry.
fn follow(rule: &mut ReplacementRule, e: &DictionaryEntry) {
    rule.mode = if e.case_sensitive { MatchMode::Exact } else { MatchMode::WordCi };
    rule.replace = match (e.kind, &e.expansion) {
        (EntryKind::Snippet, Some(expansion)) => expansion.clone(),
        _ => e.term.clone(),
    };
    rule.apps.clone_from(&e.apps);
}

/// One heard form has one spelling: drops other words' rules and suggestions for `rule`'s heard form. A learned word
/// with no rule left is rejected, so it stops steering the speech model.
fn supersede(conn: &Connection, rule: &ReplacementRule) -> Result<()> {
    let heard = rule.pattern.to_lowercase();
    let mut stmt = conn.prepare_cached(&format!("SELECT {RULE_COLS} FROM rules WHERE id <> ?1 AND status <> ?2"))?;
    let live: Vec<ReplacementRule> = stmt
        .query_map(params![rule.id, enc(&EntryStatus::Rejected)?], row_to_rule)?
        .collect::<rusqlite::Result<_>>()?;
    for r in live.iter().filter(|r| {
        r.pattern.to_lowercase() == heard && r.apps == rule.apps && r.entry != rule.entry && r.mode == rule.mode
    }) {
        conn.execute("DELETE FROM rules WHERE id = ?1", [r.id])?;
        let Some(id) = r.entry else { continue };
        let mut e = entry(conn, id)?;
        e.heard_as.retain(|h| h.to_lowercase() != heard);
        let learned = matches!(e.source, EntrySource::HistoryEdit | EntrySource::FixLast);
        if learned && entry_rules(conn, id)?.iter().all(|r| r.status == EntryStatus::Rejected) {
            e.status = EntryStatus::Rejected;
        }
        put_entry(conn, &e)?;
    }
    Ok(())
}

impl Store {
    pub fn dictionary(&self) -> Result<Vec<DictionaryEntry>> {
        let conn = self.db();
        let mut stmt = conn.prepare_cached(&format!("SELECT {ENTRY_COLS} FROM dictionary ORDER BY id"))?;
        let rows = stmt.query_map([], row_to_entry)?.collect::<rusqlite::Result<_>>()?;
        Ok(rows)
    }

    /// Inserts when `id` is 0, else updates. Returns the id. Leaves the entry's rules alone; see [`Store::save_entry`].
    pub fn upsert_entry(&self, e: &DictionaryEntry) -> Result<EntryId> {
        put_entry(&self.db(), e)
    }

    /// Saves an entry the user wrote or edited, and makes its rules match `heard_as`: one rule per heard form, and
    /// none for a form that is gone. Suggestions still waiting for an answer stay, unless the user typed the form in.
    pub fn save_entry(&self, entry: &DictionaryEntry) -> Result<DictionaryEntry> {
        let mut conn = self.db();
        let tx = conn.transaction()?;
        let mut e = entry.clone();
        let mut seen = HashSet::new();
        e.heard_as = e.heard_as.iter().map(|h| h.trim().to_string()).filter(|h| !h.is_empty()).collect();
        e.heard_as.retain(|h| seen.insert(form_key(entry, h)));
        if e.id.0 == 0 {
            // Typing in a word that is only suggested, or was refused, is a yes to that word.
            let twin: Option<i64> = tx
                .query_row(
                    "SELECT id FROM dictionary WHERE term = ?1 AND kind = ?2 AND status <> ?3",
                    params![e.term, enc(&e.kind)?, enc(&EntryStatus::Active)?],
                    |r| r.get(0),
                )
                .optional()?;
            e.id = EntryId(twin.unwrap_or(0));
        }
        e.id = put_entry(&tx, &e)?;
        let mut old = entry_rules(&tx, e.id)?;
        for heard in &e.heard_as {
            let found = old.iter().position(|r| form_key(&e, &r.pattern) == form_key(&e, heard));
            let mut rule = found.map_or_else(
                || ReplacementRule {
                    id: 0,
                    entry: Some(e.id),
                    pattern: String::new(),
                    mode: MatchMode::WordCi,
                    replace: String::new(),
                    apps: Vec::new(),
                    priority: 0,
                    phase: RulePhase::Both,
                    status: e.status,
                    hit_count: 0,
                    last_hit_at: None,
                },
                |i| old.remove(i),
            );
            rule.pattern.clone_from(heard);
            rule.status = e.status;
            follow(&mut rule, &e);
            put_rule(&tx, &rule)?;
        }
        for r in old.iter().filter(|r| r.status == EntryStatus::Active) {
            tx.execute("DELETE FROM rules WHERE id = ?1", [r.id])?;
        }
        tx.commit()?;
        Ok(e)
    }

    /// Sets the status of a word and of the rules for its heard forms. Rejecting also refuses its open suggestions.
    pub fn set_entry_status(&self, id: EntryId, status: EntryStatus) -> Result<()> {
        let mut conn = self.db();
        let tx = conn.transaction()?;
        let mut e = entry(&tx, id)?;
        e.status = status;
        put_entry(&tx, &e)?;
        for mut r in entry_rules(&tx, id)? {
            if status != EntryStatus::Rejected && !hears(&e, &r.pattern) {
                continue;
            }
            r.status = status;
            put_rule(&tx, &r)?;
            if status == EntryStatus::Active {
                supersede(&tx, &r)?;
            }
        }
        tx.commit()?;
        Ok(())
    }

    /// Saves what one correction taught (`vf_text::learn::Learned`) and returns the suggestions for the `asked`
    /// (heard, fixed) pairs.
    pub fn save_learned(
        &self,
        entries: &[DictionaryEntry],
        rules: &[ReplacementRule],
        asked: &[(String, String)],
    ) -> Result<Vec<Suggestion>> {
        let mut conn = self.db();
        let tx = conn.transaction()?;
        let mut new_ids: Vec<(&str, EntryId)> = Vec::new();
        for e in entries {
            let id = put_entry(&tx, e)?;
            if e.id.0 == 0 {
                new_ids.push((&e.term, id));
            }
        }
        for r in rules {
            let mut r = r.clone();
            if r.entry == Some(EntryId(0)) {
                r.entry = new_ids.iter().find(|(t, _)| *t == r.replace).map(|(_, id)| *id);
            }
            put_rule(&tx, &r)?;
        }
        let mut out = open_suggestions(&tx)?;
        out.retain(|s| asked.iter().any(|(heard, term)| *heard == s.heard && *term == s.term));
        tx.commit()?;
        Ok(out)
    }

    /// Spellings waiting for a yes or no, newest first.
    pub fn suggestions(&self) -> Result<Vec<Suggestion>> {
        open_suggestions(&self.db())
    }

    /// Yes makes the replacement active and takes over the heard form from any other word. No refuses this pair for
    /// good. Returns the word as it is now.
    pub fn answer_suggestion(&self, id: i64, yes: bool) -> Result<DictionaryEntry> {
        let mut conn = self.db();
        let tx = conn.transaction()?;
        let rule = tx
            .query_row(&format!("SELECT {RULE_COLS} FROM rules WHERE id = ?1"), [id], row_to_rule)
            .optional()?
            .filter(|r| r.status == EntryStatus::Candidate);
        let Some((mut rule, entry_id)) = rule.and_then(|r| r.entry.map(|e| (r, e))) else {
            bail!("no open suggestion {id}")
        };
        let mut e = entry(&tx, entry_id)?;
        if yes {
            if e.status != EntryStatus::Active {
                // Until now `heard_as` listed every suggested form; only this one has a yes.
                e.heard_as.clear();
                e.status = EntryStatus::Active;
            }
            if !hears(&e, &rule.pattern) {
                e.heard_as.push(rule.pattern.clone());
            }
            rule.status = EntryStatus::Active;
            follow(&mut rule, &e);
        } else {
            rule.status = EntryStatus::Rejected;
            if e.status == EntryStatus::Candidate {
                let others =
                    entry_rules(&tx, e.id)?.iter().any(|r| r.id != rule.id && r.status == EntryStatus::Candidate);
                if others {
                    e.heard_as.retain(|h| h.to_lowercase() != rule.pattern.to_lowercase());
                } else {
                    e.status = EntryStatus::Rejected;
                }
            }
        }
        put_entry(&tx, &e)?;
        put_rule(&tx, &rule)?;
        if yes {
            supersede(&tx, &rule)?;
        }
        tx.commit()?;
        Ok(e)
    }

    /// Words dictated on the user's own calendar day that contains `now`. Timestamps are stored in UTC.
    pub fn words_on_local_day(&self, now: &str) -> Result<u64> {
        let n: i64 = self.db().query_row(
            "SELECT COALESCE(SUM(words), 0) FROM dictations \
             WHERE date(created_at, 'localtime') = date(?1, 'localtime')",
            [now],
            |r| r.get(0),
        )?;
        Ok(n.max(0) as u64)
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
        put_rule(&self.db(), r)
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
