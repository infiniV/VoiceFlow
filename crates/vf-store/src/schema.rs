use anyhow::{Context, bail};
use rusqlite::Connection;
use std::path::Path;
use vf_core::Result;

const MIGRATIONS: &[&str] = &[V1, V2, V3, V4, V5, V6];

pub const VERSION: i64 = MIGRATIONS.len() as i64;

const V1: &str = r#"
CREATE TABLE meta (key TEXT PRIMARY KEY, value TEXT NOT NULL);
CREATE TABLE settings (id INTEGER PRIMARY KEY CHECK (id = 1), json TEXT NOT NULL);
CREATE TABLE dictations (
  id INTEGER PRIMARY KEY, created_at TEXT NOT NULL, app_id TEXT,
  raw TEXT NOT NULL, after_rules TEXT NOT NULL, after_llm TEXT, pasted TEXT NOT NULL, fin TEXT,
  edit_rate REAL, words INTEGER NOT NULL, chars INTEGER NOT NULL, audio_path TEXT, audio_ms INTEGER NOT NULL,
  stt_model TEXT NOT NULL, llm_model TEXT, t_stt_ms INTEGER, t_tail_ms INTEGER, t_rules_ms INTEGER,
  t_llm_ms INTEGER, t_paste_ms INTEGER, delivery TEXT NOT NULL);
CREATE INDEX dictations_created ON dictations(created_at DESC);
CREATE VIRTUAL TABLE dictations_fts USING fts5(pasted, fin, content='dictations', content_rowid='id');
CREATE TRIGGER dictations_fts_ai AFTER INSERT ON dictations BEGIN
  INSERT INTO dictations_fts(rowid, pasted, fin) VALUES (new.id, new.pasted, new.fin);
END;
CREATE TRIGGER dictations_fts_ad AFTER DELETE ON dictations BEGIN
  INSERT INTO dictations_fts(dictations_fts, rowid, pasted, fin) VALUES ('delete', old.id, old.pasted, old.fin);
END;
CREATE TRIGGER dictations_fts_au AFTER UPDATE OF pasted, fin ON dictations BEGIN
  INSERT INTO dictations_fts(dictations_fts, rowid, pasted, fin) VALUES ('delete', old.id, old.pasted, old.fin);
  INSERT INTO dictations_fts(rowid, pasted, fin) VALUES (new.id, new.pasted, new.fin);
END;
CREATE TABLE dictionary (
  id INTEGER PRIMARY KEY, term TEXT NOT NULL, heard_as TEXT NOT NULL DEFAULT '[]', kind TEXT NOT NULL,
  expansion TEXT, apps TEXT NOT NULL DEFAULT '[]', source TEXT NOT NULL, status TEXT NOT NULL,
  stt_bias INTEGER NOT NULL DEFAULT 1, case_sensitive INTEGER NOT NULL DEFAULT 0,
  hits INTEGER NOT NULL DEFAULT 0, misses INTEGER NOT NULL DEFAULT 0,
  created_at TEXT NOT NULL, last_used_at TEXT, UNIQUE(term, kind));
CREATE TABLE rules (
  id INTEGER PRIMARY KEY, entry_id INTEGER REFERENCES dictionary(id) ON DELETE CASCADE,
  pattern TEXT NOT NULL, mode TEXT NOT NULL, replace TEXT NOT NULL, apps TEXT NOT NULL DEFAULT '[]',
  priority INTEGER NOT NULL DEFAULT 0, phase TEXT NOT NULL, status TEXT NOT NULL,
  hit_count INTEGER NOT NULL DEFAULT 0, last_hit_at TEXT);
CREATE INDEX rules_entry ON rules(entry_id);
CREATE TABLE corrections (
  id INTEGER PRIMARY KEY, dictation_id INTEGER REFERENCES dictations(id) ON DELETE CASCADE,
  via TEXT NOT NULL, pasted TEXT NOT NULL, fin TEXT NOT NULL, ops TEXT NOT NULL,
  edit_distance_words INTEGER NOT NULL, edit_rate REAL NOT NULL, stage TEXT NOT NULL, created_at TEXT NOT NULL);
CREATE INDEX corrections_dictation ON corrections(dictation_id);
CREATE TABLE providers (id TEXT PRIMARY KEY, kind TEXT NOT NULL, name TEXT NOT NULL, base_url TEXT NOT NULL, default_model TEXT);
CREATE TABLE recordings (
  id INTEGER PRIMARY KEY, title TEXT, audio_path TEXT NOT NULL, duration_ms INTEGER NOT NULL DEFAULT 0,
  channels INTEGER NOT NULL, sample_rate INTEGER NOT NULL DEFAULT 16000, sources TEXT NOT NULL,
  language TEXT, state TEXT NOT NULL, transcript_state TEXT NOT NULL, transcript_model TEXT,
  summary TEXT, summary_state TEXT NOT NULL, summary_model TEXT, notes TEXT, tags TEXT NOT NULL DEFAULT '[]',
  created_at TEXT NOT NULL, updated_at TEXT NOT NULL, imported_from_v1 INTEGER NOT NULL DEFAULT 0);
CREATE INDEX recordings_created ON recordings(created_at DESC);
CREATE TABLE recording_segments (
  id INTEGER PRIMARY KEY, recording_id INTEGER NOT NULL REFERENCES recordings(id) ON DELETE CASCADE,
  start_ms INTEGER NOT NULL, end_ms INTEGER NOT NULL, speaker TEXT NOT NULL, text TEXT NOT NULL);
CREATE INDEX recording_segments_recording ON recording_segments(recording_id, start_ms);
"#;

/// Starred ("saved") dictations survive the retention sweep.
const V2: &str = "ALTER TABLE dictations ADD COLUMN saved INTEGER NOT NULL DEFAULT 0;";

/// Takes. `uid` names the audio file; `outcome` is NULL until the take ends, and rows from before 2.0 (and imported
/// ones) have ended; `ended_at` starts the day the audio is kept; `language` is what the take was spoken in.
const V3: &str = r#"
ALTER TABLE dictations ADD COLUMN uid TEXT;
ALTER TABLE dictations ADD COLUMN outcome TEXT DEFAULT '"Delivered"';
ALTER TABLE dictations ADD COLUMN ended_at TEXT;
ALTER TABLE dictations ADD COLUMN language TEXT;
CREATE UNIQUE INDEX dictations_uid ON dictations(uid);
"#;

/// `pauses` is a JSON list of `vf_core::Pause`, NULL for older rows. `levels` is the loudness of the whole take, see
/// `Store::set_levels`.
const V4: &str = r#"
ALTER TABLE dictations ADD COLUMN pauses TEXT;
ALTER TABLE dictations ADD COLUMN levels BLOB;
"#;

/// Snippets ("say this, get that") were saved without a heard form, so they had no rule and never did anything. Their
/// name is what you say. The same as `Store::save_entry` does for one saved now.
const V5: &str = r#"
UPDATE dictionary SET heard_as = json_insert(heard_as, '$[#]', trim(term))
WHERE kind = '"Snippet"' AND trim(coalesce(expansion, ''), char(9, 10, 13, 32)) <> '' AND trim(term) <> ''
  AND NOT EXISTS (SELECT 1 FROM json_each(heard_as) WHERE lower(value) = lower(trim(term)));
INSERT INTO rules (entry_id, pattern, mode, replace, apps, priority, phase, status)
SELECT id, trim(term), CASE WHEN case_sensitive THEN '"Exact"' ELSE '"WordCi"' END, expansion, apps, 0, '"PostStt"',
  status
FROM dictionary
WHERE kind = '"Snippet"' AND trim(coalesce(expansion, ''), char(9, 10, 13, 32)) <> '' AND trim(term) <> ''
  AND NOT EXISTS (SELECT 1 FROM rules r WHERE r.entry_id = dictionary.id AND lower(r.pattern) = lower(trim(term)));
"#;

/// `sent_to` is a `vf_core::SentTo`, NULL for older rows: nobody wrote it down then, and a guess would be a false
/// promise.
const V6: &str = "ALTER TABLE dictations ADD COLUMN sent_to TEXT;";

pub fn version(conn: &Connection) -> Result<i64> {
    Ok(conn.query_row("PRAGMA user_version", [], |r| r.get(0))?)
}

/// Brings the database to [`VERSION`] in one transaction: all of it or nothing. One with data in it is copied first,
/// beside `path`; without a copy nothing is changed.
pub fn migrate(conn: &mut Connection, path: Option<&Path>) -> Result<()> {
    let from = version(conn)?;
    if from > VERSION {
        bail!("database schema version {from} is newer than this build supports ({VERSION})");
    }
    if from == VERSION {
        return Ok(());
    }
    let used: bool = conn.query_row("SELECT EXISTS (SELECT 1 FROM sqlite_master)", [], |r| r.get(0))?;
    if let Some(path) = path.filter(|_| used) {
        crate::open::back_up(conn, path, from)?;
    }
    let tx = conn.transaction()?;
    for (at, sql) in MIGRATIONS.iter().enumerate().skip(from.max(0) as usize) {
        tx.execute_batch(sql).with_context(|| format!("migration {at} -> {}", at + 1))?;
        #[cfg(test)]
        if std::env::var("VF_TEST_DIE_AFTER").is_ok_and(|v| v == at.to_string()) {
            std::process::abort();
        }
    }
    tx.pragma_update(None, "user_version", VERSION)?;
    tx.commit()?;
    log::info!("store migrated from schema {from} to {VERSION}");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_version_1_row_survives_every_migration() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("v1.db");
        {
            let c = Connection::open(&path).unwrap();
            c.execute_batch(V1).unwrap();
            c.pragma_update(None, "user_version", 1).unwrap();
            c.execute(
                "INSERT INTO dictations (created_at, raw, after_rules, pasted, words, chars, audio_path, audio_ms, \
                 stt_model, delivery) \
                 VALUES ('2026-12-01T00:00:00Z', 'hi', 'hi', 'hi', 1, 2, '/a.wav', 0, 'm', '{\"Copied\":{\"reason\":\"\"}}')",
                [],
            )
            .unwrap();
        }
        let store = crate::Store::open(&path).unwrap();
        let d = store.last_dictation().unwrap().unwrap();
        assert_eq!((d.pasted.as_str(), d.saved, d.has_audio), ("hi", false, true));
        assert_eq!(d.outcome, Some(vf_core::Outcome::Delivered));
        assert_eq!(d.ended_at, None);
        assert!(store.unfinished_takes().unwrap().is_empty());
        let v: i64 = store.db().query_row("PRAGMA user_version", [], |r| r.get(0)).unwrap();
        assert_eq!(v, VERSION);
    }

    #[test]
    fn version_3_rows_all_survive_and_have_no_times() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("v3.db");
        {
            let c = Connection::open(&path).unwrap();
            for sql in [V1, V2, V3] {
                c.execute_batch(sql).unwrap();
            }
            c.pragma_update(None, "user_version", 3).unwrap();
            for (uid, pasted, outcome) in [
                ("a", "hello there", Some(r#""Delivered""#)),
                ("b", "", Some(r#"{"Failed":{"error":"boom"}}"#)),
                ("c", "", None),
            ] {
                c.execute(
                    "INSERT INTO dictations (created_at, raw, after_rules, pasted, words, chars, audio_path, audio_ms, \
                     stt_model, delivery, uid, outcome) \
                     VALUES ('2026-12-24T00:00:00Z', ?2, ?2, ?2, 0, 0, 'takes/' || ?1 || '.wav', 900, 'm', \
                     '{\"Copied\":{\"reason\":\"\"}}', ?1, ?3)",
                    [Some(uid), Some(pasted), outcome],
                )
                .unwrap();
            }
        }
        let store = crate::Store::open(&path).unwrap();
        let rows = store.list_dictations(&vf_core::HistoryQuery::default()).unwrap().items;
        let texts: Vec<&str> = rows.iter().map(|r| r.pasted.as_str()).collect();
        assert_eq!(texts, ["", "", "hello there"]);
        assert!(rows.iter().all(|r| r.pauses.is_empty() && r.has_audio && r.audio_ms == 900));
        assert!(rows.iter().all(|r| store.levels(r.id.unwrap()).unwrap().is_none()));
        assert_eq!(store.unfinished_takes().unwrap().len(), 1);
        assert!(matches!(rows[1].outcome, Some(vf_core::Outcome::Failed { .. })));
    }

    #[test]
    fn an_old_snippet_gets_the_rule_it_never_had() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("v3.db");
        {
            let c = Connection::open(&path).unwrap();
            for sql in &MIGRATIONS[..3] {
                c.execute_batch(sql).unwrap();
            }
            c.pragma_update(None, "user_version", 3).unwrap();
            for (term, kind, expansion) in
                [("sig", "Snippet", Some("Best,\nsig")), ("nothing", "Snippet", Some(" \n")), ("Tauri", "Vocab", None)]
            {
                c.execute(
                    "INSERT INTO dictionary (term, kind, expansion, source, status, created_at) \
                     VALUES (?1, ?2, ?3, '\"Manual\"', '\"Active\"', '2026-12-01T00:00:00Z')",
                    rusqlite::params![term, format!("\"{kind}\""), expansion],
                )
                .unwrap();
            }
        }
        let store = crate::Store::open(&path).unwrap();
        let rules = store.rules().unwrap();
        assert_eq!(rules.len(), 1, "an empty text must not delete words: {rules:?}");
        assert_eq!((rules[0].pattern.as_str(), rules[0].replace.as_str()), ("sig", "Best,\nsig"));
        assert_eq!((rules[0].phase, rules[0].status), (vf_core::RulePhase::PostStt, vf_core::EntryStatus::Active));
        let words = store.dictionary().unwrap();
        assert_eq!(words[0].heard_as, ["sig"]);
        assert!(words[1].heard_as.is_empty() && words[2].heard_as.is_empty());
        // Saving it again changes nothing.
        store.save_entry(&words[0]).unwrap();
        assert_eq!(store.rules().unwrap(), rules);
    }

    #[test]
    fn every_older_version_arrives_at_the_newest_with_every_row_and_a_copy_from_before() {
        for from in 1..MIGRATIONS.len() {
            let dir = tempfile::tempdir().unwrap();
            let path = dir.path().join("old.db");
            {
                let c = Connection::open(&path).unwrap();
                for sql in &MIGRATIONS[..from] {
                    c.execute_batch(sql).unwrap();
                }
                c.pragma_update(None, "user_version", from as i64).unwrap();
                c.execute_batch(
                    r#"
INSERT INTO dictations (created_at, raw, after_rules, pasted, words, chars, audio_ms, stt_model, delivery)
VALUES ('2026-12-24T00:00:00Z', 'hi', 'hi', 'hi', 1, 2, 900, 'm', '{"Copied":{"reason":""}}'),
       ('2026-12-24T00:00:01Z', 'yo', 'yo', 'yo', 1, 2, 900, 'm', '{"Copied":{"reason":""}}');
INSERT INTO dictionary (term, heard_as, kind, expansion, source, status, created_at)
VALUES ('Tauri', '["tory"]', '"Replacement"', NULL, '"Manual"', '"Active"', 'then'),
       ('sig', '[]', '"Snippet"', 'Best', '"Manual"', '"Active"', 'then');
INSERT INTO rules (entry_id, pattern, mode, replace, phase, status)
VALUES (1, 'tory', '"WordCi"', 'Tauri', '"Both"', '"Active"');
INSERT INTO recordings (audio_path, channels, sources, state, transcript_state, summary_state, created_at, updated_at)
VALUES ('a.wav', 2, '["Mic","Loopback"]', '"Finished"', '"Done"', '"Idle"', 'then', 'then');
INSERT INTO recording_segments (recording_id, start_ms, end_ms, speaker, text) VALUES (1, 0, 900, '"Me"', 'hello');
"#,
                )
                .unwrap();
                if from >= 4 {
                    c.execute("UPDATE dictations SET pauses = '[{\"word\":1,\"at_ms\":500}]' WHERE id = 1", [])
                        .unwrap();
                }
            }
            let store = crate::Store::open(&path).unwrap();
            let v: i64 = store.db().query_row("PRAGMA user_version", [], |r| r.get(0)).unwrap();
            assert_eq!((v, VERSION), (6, 6), "from {from}");
            let takes = store.list_dictations(&vf_core::HistoryQuery::default()).unwrap().items;
            assert_eq!(takes.iter().map(|d| d.pasted.as_str()).collect::<Vec<_>>(), ["yo", "hi"], "from {from}");
            assert_eq!(takes[1].pauses.len(), usize::from(from >= 4), "from {from}");
            assert!(takes.iter().all(|d| d.sent_to == vf_core::SentTo::Unknown), "from {from}");
            let terms: Vec<String> = store.dictionary().unwrap().into_iter().map(|e| e.term).collect();
            assert_eq!(terms, ["Tauri", "sig"], "from {from}");
            let mut patterns: Vec<String> = store.rules().unwrap().into_iter().map(|r| r.pattern).collect();
            patterns.sort();
            // Schema 5 gave every snippet its rule. A database that is there already has them from the app, not from here.
            let want: &[&str] = if from < 5 { &["sig", "tory"] } else { &["tory"] };
            assert_eq!(patterns, want, "from {from}");
            let meetings = store.recordings().unwrap();
            assert_eq!(meetings.len(), 1, "from {from}");
            assert_eq!(store.segments(meetings[0].id).unwrap().len(), 1, "from {from}");
            let copy = Connection::open(dir.path().join(format!("backups/old-schema{from}.db"))).unwrap();
            let kept: (i64, i64, i64) = copy
                .query_row(
                    "SELECT (SELECT count(*) FROM dictations), (SELECT count(*) FROM rules), user_version FROM pragma_user_version",
                    [],
                    |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
                )
                .unwrap();
            assert_eq!(kept, (2, 1, from as i64), "the copy is from before");
        }
    }

    /// Not a test by itself: `killed_half_way` runs it in a program of its own, which dies during the migration.
    #[test]
    fn migrate_what_the_environment_names() {
        if let Some(path) = std::env::var_os("VF_TEST_MIGRATE") {
            crate::Store::open(Path::new(&path)).unwrap();
        }
    }

    #[test]
    fn killed_half_way_the_old_database_is_whole_and_the_next_start_finishes() {
        for after in 1..MIGRATIONS.len() {
            let dir = tempfile::tempdir().unwrap();
            let path = dir.path().join("voiceflow.db");
            {
                let c = Connection::open(&path).unwrap();
                c.execute_batch(V1).unwrap();
                c.pragma_update(None, "journal_mode", "WAL").unwrap();
                c.pragma_update(None, "user_version", 1).unwrap();
                // Enough to make SQLite write unfinished changes to the disk.
                c.execute_batch(
                    r#"WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i + 1 FROM n WHERE i < 2000)
                    INSERT INTO dictionary (term, heard_as, kind, expansion, source, status, created_at)
                    SELECT 'sig' || i, '[]', '"Snippet"', printf('%.2000c', 'x'), '"Manual"', '"Active"', 'then' FROM n"#,
                )
                .unwrap();
            }
            let before = std::fs::read(&path).unwrap();
            let died = std::process::Command::new(std::env::current_exe().unwrap())
                .args(["--exact", "schema::tests::migrate_what_the_environment_names"])
                .env("VF_TEST_MIGRATE", &path)
                .env("VF_TEST_DIE_AFTER", after.to_string())
                .output()
                .unwrap();
            assert!(!died.status.success(), "it was to die after {after}");
            assert!(std::fs::read(&path).unwrap() == before, "after {after}: the old file changed");
            assert_eq!(version(&Connection::open(&path).unwrap()).unwrap(), 1, "after {after}");
            let (store, trouble) = crate::open_for_app(&path).unwrap();
            assert_eq!((trouble, store.rules().unwrap().len()), (None, 2000), "after {after}");
            assert!(dir.path().join("backups/voiceflow-schema1.db").exists());
        }
    }

    #[test]
    fn two_copies_are_kept() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("voiceflow.db");
        let store = crate::Store::open(&path).unwrap();
        for v in [2, 10, 9] {
            crate::open::back_up(&store.db(), &path, v).unwrap();
        }
        let mut names: Vec<_> =
            std::fs::read_dir(dir.path().join("backups")).unwrap().map(|e| e.unwrap().file_name()).collect();
        names.sort();
        assert_eq!(names, ["voiceflow-schema10.db", "voiceflow-schema9.db"]);
    }
}
