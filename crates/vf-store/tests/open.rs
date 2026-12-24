//! What the app gets at start from a database in any state.
use rusqlite::Connection;
use std::path::{Path, PathBuf};
use vf_core::*;
use vf_store::{Store, Trouble, open_for_app};

const NOW: &str = "2026-12-24T12:00:00Z";
/// Takes back what version 4 and later add, as far as adding it again would fail.
const UNDO_4: &str = "ALTER TABLE dictations DROP COLUMN pauses; ALTER TABLE dictations DROP COLUMN levels; \
                      ALTER TABLE dictations DROP COLUMN sent_to";

fn take(text: &str) -> DictationRecord {
    serde_json::from_value(serde_json::json!({
        "id": null, "created_at": NOW, "app": null, "raw": text, "after_rules": text, "after_llm": null, "pasted": text,
        "fin": null, "edit_rate": null, "audio_ms": 900, "stt_model": "m", "llm_model": null, "t_stt_ms": 0, "t_tail_ms": 0,
        "t_rules_ms": 0, "t_llm_ms": null, "t_paste_ms": 0, "delivery": {"Copied": {"reason": ""}}, "saved": false,
        "outcome": "Delivered", "ended_at": NOW, "has_audio": false, "pauses": []
    }))
    .unwrap()
}

fn word(term: &str, heard: &str) -> DictionaryEntry {
    serde_json::from_value(serde_json::json!({
        "id": 0, "term": term, "heard_as": [heard], "kind": "Replacement", "expansion": null, "apps": [], "source": "Manual",
        "status": "Active", "stt_bias": true, "case_sensitive": false, "hits": 0, "misses": 0, "created_at": NOW,
        "last_used_at": null
    }))
    .unwrap()
}

fn meeting(title: &str, audio: &Path) -> Recording {
    Recording {
        id: RecordingId(0),
        title: Some(title.into()),
        audio_path: audio.into(),
        duration_ms: 900,
        channels: 1,
        sources: vec![DeviceKind::Mic],
        state: RecordingState::Finished,
        transcript: JobState::Done,
        summary: JobState::Idle,
        summary_text: None,
        notes: None,
        created_at: NOW.into(),
        updated_at: NOW.into(),
        imported_from_v1: false,
    }
}

/// Two takes, a word with its rule, a meeting and a dark theme.
fn seed() -> (tempfile::TempDir, PathBuf) {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("voiceflow.db");
    let s = Store::open(&path).unwrap();
    for t in ["one", "two"] {
        s.insert_dictation(&take(t), None).unwrap();
    }
    s.save_entry(&word("Tauri", "tory")).unwrap();
    let id = s.insert_recording(&meeting("standup", &dir.path().join("recordings/a.wav"))).unwrap();
    s.set_segments(id, &[MeetingSegment { start_ms: 0, end_ms: 9, speaker: Speaker::Me, text: "hello".into() }])
        .unwrap();
    let mut settings = Settings::default();
    settings.ui.theme = Theme::Dark;
    s.save_settings(&settings).unwrap();
    (dir, path)
}

fn sql(path: &Path, sql: &str) {
    Connection::open(path).unwrap().execute_batch(sql).unwrap();
}

fn texts(s: &Store) -> Vec<String> {
    let mut all: Vec<String> =
        s.list_dictations(&HistoryQuery::default()).unwrap().items.into_iter().map(|d| d.pasted).collect();
    all.sort();
    all
}

fn terms(s: &Store) -> Vec<String> {
    s.dictionary().unwrap().into_iter().map(|e| e.term).collect()
}

fn names(dir: &Path, part: &str) -> Vec<PathBuf> {
    let all = std::fs::read_dir(dir).map(|d| d.map(|e| e.unwrap().path()).collect::<Vec<_>>()).unwrap_or_default();
    all.into_iter().filter(|p| p.to_string_lossy().contains(part)).collect()
}

/// The user's history is elsewhere, their settings and words are not.
fn stands_in(s: &Store) {
    assert_eq!(texts(s), [] as [&str; 0]);
    assert_eq!(s.load_settings().unwrap().0.ui.theme, Theme::Dark);
    assert_eq!((terms(s), s.rules().unwrap().len()), (vec!["Tauri".to_string()], 1));
}

#[test]
fn a_good_database_opens_as_it_is() {
    let (dir, path) = seed();
    let (s, trouble) = open_for_app(&path).unwrap();
    assert_eq!((texts(&s), trouble), (vec!["one".to_string(), "two".into()], None));
    assert!(!dir.path().join("backups").exists(), "nothing to migrate, nothing to copy");
    assert_eq!(open_for_app(&dir.path().join("new/voiceflow.db")).unwrap().1, None);
}

#[test]
fn a_newer_database_is_left_alone_and_gets_the_meanwhile_when_it_opens_again() {
    let (dir, path) = seed();
    let now = vf_store::SCHEMA_VERSION;
    sql(&path, "PRAGMA user_version = 99; CREATE TABLE tomorrow (x)");
    let before = std::fs::read(&path).unwrap();
    {
        let (s, trouble) = open_for_app(&path).unwrap();
        assert_eq!(trouble, Some(Trouble::Newer));
        stands_in(&s);
        let id = s.insert_dictation(&take("three"), None).unwrap();
        s.set_fin(id, "Three", 0.5).unwrap();
        s.save_entry(&word("Kubernetes", "cooper netties")).unwrap();
        s.save_entry(&word("Loose", "lose")).unwrap();
        let id = s.insert_recording(&meeting("retro", Path::new("/elsewhere/b.wav"))).unwrap();
        s.set_segments(id, &[MeetingSegment { start_ms: 0, end_ms: 9, speaker: Speaker::Me, text: "bye".into() }])
            .unwrap();
    }
    // The next start finds the same.
    assert_eq!(texts(&open_for_app(&path).unwrap().0), ["three"]);
    assert_eq!(std::fs::read(&path).unwrap(), before, "a newer database is never written to");

    sql(&path, &format!("PRAGMA user_version = {now}"));
    let (s, trouble) = open_for_app(&path).unwrap();
    assert_eq!((texts(&s), trouble), (vec!["one".to_string(), "three".into(), "two".into()], None));
    assert_eq!(terms(&s), ["Tauri", "Kubernetes", "Loose"]);
    let rules = s.rules().unwrap();
    assert_eq!(rules.len(), 3, "{rules:?}");
    for r in &rules {
        let e = s.dictionary().unwrap().into_iter().find(|e| Some(e.id) == r.entry).unwrap();
        assert_eq!((&e.heard_as[0], &e.term), (&r.pattern, &r.replace));
    }
    let said: Vec<(String, String)> = s
        .recordings()
        .unwrap()
        .into_iter()
        .map(|r| (r.title.unwrap(), s.segments(r.id).unwrap().remove(0).text))
        .collect();
    assert_eq!(said, [("retro".into(), "bye".into()), ("standup".to_string(), "hello".to_string())]);
    assert_eq!(names(&dir.path().join("backups"), "voiceflow-side-").len(), 1);
    assert!(!dir.path().join("voiceflow-side.db").exists());
    drop(s);
    assert_eq!(texts(&open_for_app(&path).unwrap().0).len(), 3, "once is enough");
}

#[test]
fn rows_that_were_added_are_not_added_again_when_the_side_file_stayed() {
    let (dir, path) = seed();
    let side = dir.path().join("voiceflow-side.db");
    sql(&path, "PRAGMA user_version = 99");
    open_for_app(&path).unwrap().0.insert_dictation(&take("three"), None).unwrap();
    let copy = std::fs::read(&side).unwrap();
    sql(&path, &format!("PRAGMA user_version = {}", vf_store::SCHEMA_VERSION));
    assert_eq!(texts(&open_for_app(&path).unwrap().0).len(), 3);
    std::fs::write(&side, copy).unwrap(); // the app died before it put the file away
    assert_eq!(texts(&open_for_app(&path).unwrap().0).len(), 3);
    assert!(!side.exists());
}

#[test]
fn a_failed_migration_changes_nothing_and_is_tried_again() {
    let (dir, path) = seed();
    sql(&path, "PRAGMA user_version = 3"); // it already has what version 4 adds
    let before = std::fs::read(&path).unwrap();
    let (s, trouble) = open_for_app(&path).unwrap();
    assert_eq!(trouble, Some(Trouble::NotMigrated));
    stands_in(&s);
    s.insert_dictation(&take("three"), None).unwrap();
    drop(s);
    assert_eq!(std::fs::read(&path).unwrap(), before);
    sql(&path, UNDO_4);
    let (s, trouble) = open_for_app(&path).unwrap();
    assert_eq!((texts(&s).len(), trouble), (3, None));
    let old = Connection::open(dir.path().join("backups/voiceflow-schema3.db")).unwrap();
    let n: i64 = old.query_row("SELECT count(*) FROM dictations", [], |r| r.get(0)).unwrap();
    assert_eq!(n, 2, "the copy is from before");
}

#[test]
fn without_a_copy_there_is_no_migration() {
    let (dir, path) = seed();
    sql(&path, &format!("{UNDO_4}; PRAGMA user_version = 3"));
    std::fs::write(dir.path().join("backups"), "a file where the folder should be").unwrap();
    let before = std::fs::read(&path).unwrap();
    let (s, trouble) = open_for_app(&path).unwrap();
    assert_eq!(trouble, Some(Trouble::NotMigrated));
    stands_in(&s);
    assert_eq!(std::fs::read(&path).unwrap(), before);
}

#[test]
fn a_file_that_is_no_database_is_kept_and_replaced() {
    for junk in [&b"not a database at all, but long enough to have a header of a hundred bytes. "[..], &[0u8; 4096]] {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("voiceflow.db");
        let junk = junk.repeat(4);
        std::fs::write(&path, &junk).unwrap();
        let (s, trouble) = open_for_app(&path).unwrap();
        let Some(Trouble::Damaged { kept }) = trouble else { panic!("{trouble:?}") };
        assert_eq!(std::fs::read(dir.path().join(&kept)).unwrap(), junk);
        s.insert_dictation(&take("three"), None).unwrap();
        drop(s);
        let (s, trouble) = open_for_app(&path).unwrap();
        assert_eq!((texts(&s), trouble), (vec!["three".to_string()], None));
    }
}

#[test]
fn one_damaged_table_costs_only_itself() {
    let (dir, path) = seed();
    let (page, size): (i64, i64) = {
        let c = Connection::open(&path).unwrap();
        let page =
            c.query_row("SELECT rootpage FROM sqlite_master WHERE name = 'recordings'", [], |r| r.get(0)).unwrap();
        (page, c.query_row("PRAGMA page_size", [], |r| r.get(0)).unwrap())
    };
    let mut bytes = std::fs::read(&path).unwrap();
    bytes[((page - 1) * size) as usize..(page * size) as usize].fill(0xff);
    std::fs::write(&path, &bytes).unwrap();
    let (s, trouble) = open_for_app(&path).unwrap();
    assert!(matches!(trouble, Some(Trouble::Damaged { .. })), "{trouble:?}");
    assert_eq!((texts(&s).len(), terms(&s).len(), s.recordings().unwrap().len()), (2, 1, 0));
    assert_eq!(s.load_settings().unwrap().0.ui.theme, Theme::Dark);
    assert_eq!(s.list_dictations(&HistoryQuery { search: Some("one".into()), ..Default::default() }).unwrap().total, 1);
    assert_eq!(names(dir.path(), "voiceflow-damaged-").len(), 1);
}

#[test]
fn a_wrong_search_index_is_made_again() {
    let (_dir, path) = seed();
    sql(&path, "INSERT INTO dictations_fts(dictations_fts) VALUES ('delete-all')");
    let (s, trouble) = open_for_app(&path).unwrap();
    assert_eq!((texts(&s).len(), trouble), (2, None));
}

#[cfg(unix)]
#[test]
fn a_folder_that_cannot_be_written_to_still_gives_the_settings() {
    use std::os::unix::fs::PermissionsExt;
    let (dir, path) = seed();
    let mode = |m| std::fs::set_permissions(dir.path(), std::fs::Permissions::from_mode(m)).unwrap();
    mode(0o500);
    if std::fs::write(dir.path().join("root"), "").is_ok() {
        return mode(0o700); // root may write anywhere
    }
    let got = open_for_app(&path);
    mode(0o700);
    let (s, trouble) = got.unwrap();
    assert_eq!(trouble, Some(Trouble::ReadOnly));
    stands_in(&s);
}

#[cfg(unix)]
#[test]
fn a_database_that_cannot_be_opened_is_left_alone() {
    use std::os::unix::fs::PermissionsExt;
    let (_dir, path) = seed();
    let mode = |m| std::fs::set_permissions(&path, std::fs::Permissions::from_mode(m)).unwrap();
    mode(0o000);
    if std::fs::read(&path).is_ok() {
        return; // root may read anything
    }
    let (s, trouble) = open_for_app(&path).unwrap();
    assert_eq!(trouble, Some(Trouble::Closed));
    s.insert_dictation(&take("three"), None).unwrap();
    drop(s);
    mode(0o600);
    assert_eq!(texts(&open_for_app(&path).unwrap().0).len(), 3);
}

#[test]
fn unknown_values_hide_nothing_else() {
    let (_dir, path) = seed();
    let s = Store::open(&path).unwrap();
    s.upsert_provider(&Provider {
        id: ProviderId("groq".into()),
        kind: ProviderKind::OpenAiCompatible,
        name: "Groq".into(),
        base_url: "http://127.0.0.1:9".into(),
        default_model: None,
    })
    .unwrap();
    sql(
        &path,
        r#"UPDATE dictations SET outcome = '"Teleported"', delivery = '{"Beamed":1}' WHERE id = 1;
        UPDATE recordings SET state = '"Archived"', transcript_state = '"Dreaming"', summary_state = '5', sources = '["Webcam","Mic"]';
        UPDATE recording_segments SET speaker = '"Robot"';
        INSERT INTO dictionary (term, kind, source, status, created_at) VALUES ('x', '"Emoji"', '"Manual"', '"Active"', '');
        INSERT INTO rules (pattern, mode, replace, phase, status) VALUES ('x', '"Fuzzier"', 'y', '"Both"', '"Active"');
        INSERT INTO corrections (dictation_id, via, pasted, fin, ops, edit_distance_words, edit_rate, stage, created_at)
          VALUES (1, '"Telepathy"', '', '', '[]', 0, 0, '"Stt"', '');
        INSERT INTO providers (id, kind, name, base_url) VALUES ('odd', '"Telepathy"', 'Odd', '')"#,
    );
    assert_eq!(texts(&s), ["one", "two"]);
    let r = s.recordings().unwrap().remove(0);
    assert_eq!((r.state, r.sources, r.transcript), (RecordingState::Finished, vec![DeviceKind::Mic], JobState::Idle));
    assert_eq!(s.segments(r.id).unwrap()[0].text, "hello");
    assert_eq!((terms(&s).len(), s.rules().unwrap().len(), s.providers().unwrap().len()), (1, 1, 1));
    assert!(s.corrections(10).unwrap().is_empty());
}

#[test]
fn a_bad_setting_is_reset_once_and_the_old_document_is_kept() {
    let (dir, path) = seed();
    sql(&path, r#"UPDATE settings SET json = json_set(json, '$.stt.language', 7)"#);
    let (s, _) = open_for_app(&path).unwrap();
    let (settings, lost) = s.load_settings().unwrap();
    assert_eq!((settings.ui.theme, lost), (Theme::Dark, vec!["stt.language".to_string()]));
    let kept = names(dir.path(), "settings-unreadable-");
    assert_eq!(kept.len(), 1);
    assert!(std::fs::read_to_string(&kept[0]).unwrap().contains(r#""language":7"#));
    assert_eq!(s.load_settings().unwrap().1, [] as [&str; 0]);
    assert_eq!(names(dir.path(), "settings-unreadable-").len(), 1);
}

/// The old folder is copied elsewhere, and the copy plays its own files.
#[test]
fn meetings_move_with_their_folder() {
    let (dir, path) = seed();
    let new = tempfile::tempdir().unwrap();
    std::fs::copy(&path, new.path().join("voiceflow.db")).unwrap();
    let at = |d: &Path| Store::open(&d.join("voiceflow.db")).unwrap().recordings().unwrap()[0].audio_path.clone();
    std::fs::create_dir_all(dir.path().join("recordings")).unwrap();
    let s = Store::open(&path).unwrap();
    s.insert_recording(&meeting("retro", &dir.path().join("recordings/b.wav"))).unwrap();
    drop(s);
    std::fs::copy(&path, new.path().join("voiceflow.db")).unwrap();
    assert_eq!(at(dir.path()), dir.path().canonicalize().unwrap().join("recordings/b.wav"));
    assert_eq!(at(new.path()), new.path().canonicalize().unwrap().join("recordings/b.wav"));
}

#[test]
fn starting_over_leaves_an_empty_database_no_copy_and_nothing_else_touched() {
    let (dir, path) = seed();
    let out = tempfile::tempdir().unwrap();
    let theirs = out.path().join("v1.wav");
    std::fs::write(&theirs, "x").unwrap();
    let copies = [
        "backups/voiceflow-schema1.db",
        "voiceflow-damaged-1.db",
        "voiceflow-damaged-1.db-wal",
        "settings-unreadable-1.json",
        "voiceflow-side.db",
        "voiceflow-new.db",
    ];
    std::fs::create_dir_all(dir.path().join("backups")).unwrap();
    for f in copies.iter().chain(&["mine.txt"]) {
        std::fs::write(dir.path().join(f), "x").unwrap();
    }
    let s = Store::open(&path).unwrap();
    s.insert_dictation(&take("orrery"), Some(&theirs)).unwrap();
    s.insert_recording(&meeting("orrery", &theirs)).unwrap();
    s.set_meta("mic_first_words", "{}").unwrap();
    s.start_over(&path).unwrap();
    assert_eq!((texts(&s).len(), terms(&s).len(), s.recordings().unwrap().len()), (0, 0, 0));
    assert_eq!((s.providers().unwrap().len(), s.meta("mic_first_words").unwrap()), (0, None));
    for gone in copies {
        assert!(!dir.path().join(gone).exists(), "{gone}");
    }
    assert!(theirs.exists() && dir.path().join("mine.txt").exists());
    // Deleted rows stay readable in a database's free pages; a new file has none.
    for file in names(dir.path(), "voiceflow") {
        let bytes = std::fs::read(&file).unwrap();
        assert!(!bytes.windows(6).any(|w| w == b"orrery"), "{}", file.display());
    }
    // The same store goes on working, on the new file.
    s.insert_dictation(&take("after"), None).unwrap();
    drop(s);
    assert_eq!(texts(&Store::open(&path).unwrap()), ["after"]);
}

#[test]
fn starting_over_works_from_a_stand_in_and_the_next_start_is_a_first_one() {
    let (_dir, path) = seed();
    sql(&path, "PRAGMA user_version = 99");
    let (s, trouble) = open_for_app(&path).unwrap();
    assert_eq!(trouble, Some(Trouble::Newer));
    s.insert_dictation(&take("three"), None).unwrap();
    s.start_over(&path).unwrap();
    drop(s);
    let (s, trouble) = open_for_app(&path).unwrap();
    assert_eq!((texts(&s).len(), terms(&s).len(), trouble), (0, 0, None));
}

#[cfg(unix)]
#[test]
fn a_database_behind_a_link_is_named_and_stays() {
    let (dir, path) = seed();
    let out = tempfile::tempdir().unwrap();
    let theirs = out.path().join("far.db");
    std::fs::write(&theirs, "x").unwrap();
    std::fs::create_dir_all(dir.path().join("backups")).unwrap();
    std::os::unix::fs::symlink(&theirs, dir.path().join("backups/far.db")).unwrap();
    let s = Store::open(&path).unwrap();
    let e = s.start_over(&path).unwrap_err().to_string();
    assert!(e.contains("far.db"), "{e}");
    assert!(theirs.exists());
    assert_eq!(texts(&s).len(), 0, "the rest went");
}

#[test]
fn copies_go_when_history_that_old_goes() {
    let (dir, path) = seed();
    let s = Store::open(&path).unwrap();
    std::fs::create_dir_all(dir.path().join("backups")).unwrap();
    for (name, days) in [("old", 40), ("new", 2)] {
        let f = std::fs::File::create(dir.path().join(format!("backups/{name}.db"))).unwrap();
        f.set_modified(std::time::SystemTime::now() - std::time::Duration::from_secs(days * 86_400)).unwrap();
    }
    assert_eq!(s.sweep_copies(Retention::Forever).unwrap(), 0);
    assert_eq!(s.sweep_copies(Retention::Days30).unwrap(), 1);
    assert_eq!(names(&dir.path().join("backups"), "").len(), 1);
}
