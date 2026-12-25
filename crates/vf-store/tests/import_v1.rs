use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::time::SystemTime;
use vf_core::*;
use vf_store::Store;

const V1_SCHEMA: &str = r#"
PRAGMA foreign_keys = OFF;
CREATE TABLE settings (key TEXT PRIMARY KEY, value TEXT NOT NULL);
CREATE TABLE history (
    id INTEGER PRIMARY KEY AUTOINCREMENT, text TEXT NOT NULL, char_count INTEGER NOT NULL,
    word_count INTEGER NOT NULL, created_at TEXT NOT NULL,
    audio_relpath TEXT, audio_duration_ms INTEGER, audio_size_bytes INTEGER, audio_mime TEXT);
CREATE TABLE recordings (
    id INTEGER PRIMARY KEY AUTOINCREMENT, title TEXT NOT NULL, audio_relpath TEXT, audio_duration_ms INTEGER,
    audio_size_bytes INTEGER, audio_sample_rate INTEGER, audio_channels INTEGER, sources TEXT NOT NULL DEFAULT '[]',
    language TEXT, transcript TEXT, transcript_status TEXT NOT NULL DEFAULT 'pending',
    transcript_progress REAL NOT NULL DEFAULT 0, transcript_error TEXT, summary TEXT, summary_provider TEXT,
    summary_status TEXT NOT NULL DEFAULT 'idle', summary_progress REAL NOT NULL DEFAULT 0, summary_error TEXT,
    tags TEXT NOT NULL DEFAULT '[]', notes TEXT, recorder_state TEXT, created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL, transcript_model TEXT);
CREATE INDEX idx_recordings_created_at ON recordings(created_at DESC);
CREATE TABLE recording_segments (
    id INTEGER PRIMARY KEY AUTOINCREMENT, recording_id INTEGER NOT NULL, start_ms INTEGER NOT NULL,
    end_ms INTEGER NOT NULL, text TEXT NOT NULL,
    FOREIGN KEY(recording_id) REFERENCES recordings(id) ON DELETE CASCADE);
CREATE INDEX idx_recording_segments_recording ON recording_segments(recording_id);

INSERT INTO settings VALUES
  ('language', 'auto'), ('model', 'tiny'), ('device', 'auto'), ('auto_start', 'true'), ('retention', '90'),
  ('theme', 'dark'), ('onboarding_complete', 'true'), ('hold_hotkey', 'ctrl+win'), ('microphone', '-1'),
  ('hold_hotkey_enabled', 'true'), ('show_popup', 'false'), ('llm_preset', 'groq'),
  ('llm_endpoint', 'https://api.groq.com/openai/v1'), ('llm_model', 'llama-3.3-70b-versatile'),
  ('llm_prompt_template', 'Summarize {transcript}');

INSERT INTO history (id, text, char_count, word_count, created_at, audio_relpath, audio_duration_ms) VALUES
  (52, 'Hi', 2, 1, '2026-06-11T17:25:39.186465', NULL, NULL),
  (53, 'Testing one two', 15, 3, '2026-06-11T17:38:46.794950', 'audio/history_53.wav', 2100),
  (54, '.', 1, 1, '2026-06-11T17:40:00', NULL, NULL),
  (55, '  ?! ', 5, 1, '2026-06-11T17:41:00', NULL, NULL),
  (57, '', 0, 0, '2026-06-11T17:42:00', NULL, NULL),
  (56, 'The quick brown fox jumps over.', 31, 6, '2026-06-12T02:38:04.830430', NULL, NULL);

INSERT INTO recordings (id, title, audio_relpath, audio_duration_ms, audio_sample_rate, audio_channels, sources,
    language, transcript, transcript_status, transcript_error, summary, summary_provider, summary_status,
    summary_error, tags, notes, recorder_state, created_at, updated_at, transcript_model) VALUES
  (1, 'Standup', 'recordings/1_Standup.wav', 600000, 16000, 2, '["mic", "loopback"]', 'en', 'hello there',
   'done', NULL, '## TL;DR', 'groq:llama-3.3-70b-versatile', 'done', NULL, '["work"]', 'n1', NULL,
   '2026-05-12T16:57:02.921250', '2026-05-12T17:02:18.483817', 'base'),
  (2, 'Crashed', 'recordings/2_Crashed.wav', NULL, NULL, NULL, '["loopback"]', NULL, NULL,
   'transcribing', NULL, NULL, NULL, 'summarizing', NULL, '[]', NULL, 'paused',
   '2026-05-13T10:00:00', '2026-05-13T10:05:00', NULL),
  (5, 'Broken', 'recordings/5_Broken.wav', 1000, 16000, 1, '["mic"]', 'en', NULL,
   'error', 'audio file missing on disk', NULL, NULL, 'error', NULL, 'not json', NULL, 'recording',
   '2026-05-14T10:00:00', '2026-05-14T10:00:01', NULL);

INSERT INTO recording_segments (recording_id, start_ms, end_ms, text) VALUES
  (1, 4000, 5000, 'second'), (1, 0, 3500, 'first'), (1, 6000, 7000, 'third'),
  (5, 0, 900, 'only'), (9, 0, 1, 'orphan');
"#;

struct Snapshot {
    bytes: Vec<u8>,
    mtime: SystemTime,
    listing: BTreeMap<String, u64>,
}

fn snapshot(db: &Path) -> Snapshot {
    let listing = std::fs::read_dir(db.parent().unwrap())
        .unwrap()
        .map(|e| {
            let e = e.unwrap();
            (e.file_name().to_string_lossy().into_owned(), e.metadata().unwrap().len())
        })
        .collect();
    Snapshot { bytes: std::fs::read(db).unwrap(), mtime: std::fs::metadata(db).unwrap().modified().unwrap(), listing }
}

fn fixture(tmp: &Path) -> PathBuf {
    let root = tmp.join(".VoiceFlow");
    for (folder, file) in [("recordings", "1_Standup.wav"), ("audio", "history_53.wav")] {
        std::fs::create_dir_all(root.join(folder)).unwrap();
        std::fs::write(root.join(folder).join(file), format!("sound of {file}")).unwrap();
    }
    let db = root.join("VoiceFlow.db");
    let conn = rusqlite::Connection::open(&db).unwrap();
    conn.execute_batch(V1_SCHEMA).unwrap();
    conn.close().unwrap();
    db
}

#[test]
fn import_maps_every_table_and_never_writes_the_source() {
    let tmp = tempfile::tempdir().unwrap();
    let v1 = fixture(tmp.path());
    let ours = tmp.path().canonicalize().unwrap().join("v2");
    let before = snapshot(&v1);
    std::thread::sleep(std::time::Duration::from_millis(20));

    let store = Store::open(&tmp.path().join("v2/voiceflow.db")).unwrap();
    let report = store.import_v1(&v1).unwrap();

    let after = snapshot(&v1);
    assert!(after.bytes == before.bytes, "v1 bytes changed");
    assert_eq!(after.mtime, before.mtime, "v1 mtime changed");
    assert_eq!(after.listing, before.listing, "no -wal/-shm/-journal or other file appeared next to v1");

    assert_eq!(
        (report.dictations, report.recordings, report.segments),
        (3, 3, 4),
        "punctuation-only and empty rows are skipped"
    );
    assert!(report.settings);
    let keyring: Vec<(&str, &str)> = report.keyring.iter().map(|(p, id)| (p.as_str(), id.0.as_str())).collect();
    assert_eq!(
        keyring,
        [
            ("openai", "openai"),
            ("groq", "groq"),
            ("openrouter", "openrouter"),
            ("ollama", "ollama"),
            ("custom", "custom")
        ]
    );

    let s = store.load_settings().unwrap().0;
    assert_eq!(report.v1_settings.as_ref(), Some(&s));
    assert!(s.general.onboarding_done);
    assert_eq!(s.history.retention, Retention::Days90);
    assert_eq!(s.ui.theme, Theme::Dark);
    assert!(!s.ui.overlay);
    assert_eq!(s.hotkeys.hold, Some("Ctrl+Super".parse().unwrap()));
    assert_eq!(s.hotkeys.toggle, None);
    assert_eq!(s.stt.model.0, DEFAULT_MODEL);
    assert_eq!(s.meetings.summary_provider, Some(ProviderId("groq".into())));
    assert_eq!(s.meetings.summary_prompt.as_deref(), Some("Summarize {transcript}"));
    assert_eq!(
        store.providers().unwrap(),
        vec![Provider {
            id: ProviderId("groq".into()),
            kind: ProviderKind::OpenAiCompatible,
            name: "Groq".into(),
            base_url: "https://api.groq.com/openai/v1".into(),
            default_model: Some("llama-3.3-70b-versatile".into()),
        }]
    );

    let page = store.list_dictations(&HistoryQuery::default()).unwrap();
    assert_eq!(page.total, 3);
    let texts: Vec<&str> = page.items.iter().map(|d| d.pasted.as_str()).collect();
    assert_eq!(texts, ["The quick brown fox jumps over.", "Testing one two", "Hi"]);
    let d = &page.items[1];
    assert_eq!((d.raw.as_str(), d.after_rules.as_str()), ("Testing one two", "Testing one two"));
    assert_eq!((d.created_at.as_str(), d.audio_ms, d.fin.as_ref()), ("2026-06-11T17:38:46.794950", 2100, None));
    assert_eq!(d.stt_model.0, "v1:tiny");
    assert_eq!(d.delivery, Delivery::Copied { reason: "imported from v1".into() });
    assert_eq!(store.dictation_audio(d.id.unwrap()).unwrap(), Some(ours.join("audio/v1-history_53.wav")));
    assert_eq!(store.stats("2026-06-11").unwrap().words, 10, "v1 word counts are kept");
    assert_eq!(
        store.list_dictations(&HistoryQuery { search: Some("quick fox".into()), ..Default::default() }).unwrap().total,
        1
    );

    let r1 = store.recording(RecordingId(1)).unwrap().unwrap();
    assert_eq!(
        r1,
        Recording {
            id: RecordingId(1),
            title: Some("Standup".into()),
            audio_path: ours.join("recordings/v1-1_Standup.wav"),
            duration_ms: 600_000,
            channels: 2,
            sources: vec![DeviceKind::Mic, DeviceKind::Loopback],
            state: RecordingState::Finished,
            transcript: JobState::Done,
            summary: JobState::Done,
            summary_text: Some("## TL;DR".into()),
            notes: Some("n1".into()),
            created_at: "2026-05-12T16:57:02.921250".into(),
            updated_at: "2026-05-12T17:02:18.483817".into(),
            imported_from_v1: true,
        }
    );
    for d in ["audio/v1-history_53.wav", "recordings/v1-1_Standup.wav"] {
        assert!(std::fs::read_to_string(ours.join(d)).unwrap().starts_with("sound of"), "{d}");
    }
    let r2 = store.recording(RecordingId(2)).unwrap().unwrap();
    assert_eq!((r2.state, r2.channels, r2.duration_ms), (RecordingState::Paused, 1, 0));
    assert_eq!((r2.transcript, r2.summary), (JobState::Idle, JobState::Idle));
    let r5 = store.recording(RecordingId(5)).unwrap().unwrap();
    assert_eq!(r5.state, RecordingState::Recording, "unfinished rows go through v2 recovery");
    assert_eq!(r5.transcript, JobState::Failed { error: "audio file missing on disk".into() });
    assert_eq!(r5.summary, JobState::Failed { error: "summary failed in v1".into() });
    assert_eq!(store.recordings().unwrap().iter().map(|r| r.id.0).collect::<Vec<_>>(), vec![5, 2, 1], "newest first");

    let seg_text = |id| store.segments(RecordingId(id)).unwrap().into_iter().map(|s| s.text).collect::<Vec<_>>();
    assert_eq!(seg_text(1), ["first", "second", "third"]);
    assert_eq!(seg_text(5), ["only"]);
    assert!(store.segments(RecordingId(1)).unwrap().iter().all(|s| s.speaker == Speaker::Unknown));

    assert_eq!(store.meta("migrated_from_v1").unwrap(), Some(v1.to_string_lossy().into_owned()));
    assert_eq!(store.import_v1(&v1).unwrap(), vf_store::ImportReport::default());
    assert_eq!(store.list_dictations(&HistoryQuery::default()).unwrap().total, 3);
    assert_eq!(store.recordings().unwrap().len(), 3);

    let after = snapshot(&v1);
    assert!(after.bytes == before.bytes && after.mtime == before.mtime && after.listing == before.listing);
}

#[test]
fn import_into_a_used_store_keeps_its_settings_providers_and_ids() {
    let tmp = tempfile::tempdir().unwrap();
    let v1 = fixture(tmp.path());
    let store = Store::open(&tmp.path().join("v2/voiceflow.db")).unwrap();
    let mut mine = Settings::default();
    mine.ui.theme = Theme::Light;
    store.save_settings(&mine).unwrap();
    let groq = Provider {
        id: ProviderId("groq".into()),
        kind: ProviderKind::OpenAiCompatible,
        name: "My Groq".into(),
        base_url: "http://proxy/v1".into(),
        default_model: None,
    };
    store.upsert_provider(&groq).unwrap();
    let existing = Recording {
        id: RecordingId(0),
        title: Some("v2 first".into()),
        audio_path: "/x.wav".into(),
        duration_ms: 1,
        channels: 1,
        sources: vec![DeviceKind::Mic],
        state: RecordingState::Finished,
        transcript: JobState::Idle,
        summary: JobState::Idle,
        summary_text: None,
        notes: None,
        created_at: "2026-12-24T00:00:00Z".into(),
        updated_at: "2026-12-24T00:00:00Z".into(),
        imported_from_v1: false,
    };
    assert_eq!(store.insert_recording(&existing).unwrap(), RecordingId(1));

    let report = store.import_v1(&v1).unwrap();
    assert!(!report.settings);
    assert_eq!(report.v1_settings.unwrap().ui.theme, Theme::Dark);
    assert_eq!(store.load_settings().unwrap().0, mine);
    assert_eq!(store.providers().unwrap(), vec![groq]);

    assert_eq!(store.recording(RecordingId(1)).unwrap().unwrap().title.as_deref(), Some("v2 first"));
    let moved = store.recordings().unwrap().into_iter().find(|r| r.title.as_deref() == Some("Standup")).unwrap();
    assert!(moved.id.0 > 5, "colliding v1 id 1 gets a fresh id");
    let texts: Vec<String> = store.segments(moved.id).unwrap().into_iter().map(|s| s.text).collect();
    assert_eq!(texts, ["first", "second", "third"]);
    assert!(store.segments(RecordingId(1)).unwrap().is_empty());
}

/// All of v1's folder: every file and folder with its size, time and bytes.
fn everything(dir: &Path) -> BTreeMap<PathBuf, (Vec<u8>, SystemTime)> {
    let mut out = BTreeMap::new();
    for e in std::fs::read_dir(dir).unwrap().map(|e| e.unwrap().path()) {
        let time = std::fs::metadata(&e).unwrap().modified().unwrap();
        if e.is_dir() {
            out.extend(everything(&e));
            out.insert(e, (Vec::new(), time));
        } else {
            out.insert(e.clone(), (std::fs::read(&e).unwrap(), time));
        }
    }
    out
}

#[test]
fn deleting_what_was_imported_leaves_v1_whole() {
    let tmp = tempfile::tempdir().unwrap();
    let v1 = fixture(tmp.path());
    let before = everything(v1.parent().unwrap());
    let store = Store::open(&tmp.path().join("v2/voiceflow.db")).unwrap();
    store.import_v1(&v1).unwrap();
    store.delete_recording(RecordingId(1)).unwrap();
    assert!(!tmp.path().join("v2/recordings/v1-1_Standup.wav").exists());
    store.start_over(&tmp.path().join("v2/voiceflow.db")).unwrap();
    assert!(vf_core::clear_inside(&tmp.path().join("v2"), "audio").unwrap().is_empty());
    assert!(!tmp.path().join("v2/audio/v1-history_53.wav").exists());
    assert_eq!(store.list_dictations(&HistoryQuery::default()).unwrap().total, 0);
    assert!(everything(v1.parent().unwrap()) == before, "v1 changed");
}

#[test]
fn an_import_that_fails_leaves_no_copies_and_can_be_tried_again() {
    let tmp = tempfile::tempdir().unwrap();
    let v1 = fixture(tmp.path());
    let before = everything(v1.parent().unwrap());
    let ours = tmp.path().join("v2");
    let store = Store::open(&ours.join("voiceflow.db")).unwrap();
    let other = rusqlite::Connection::open(ours.join("voiceflow.db")).unwrap();
    other
        .execute_batch("CREATE TRIGGER full BEFORE INSERT ON recordings BEGIN SELECT RAISE(ABORT, 'full'); END")
        .unwrap();
    assert!(store.import_v1(&v1).is_err());
    assert_eq!(store.list_dictations(&HistoryQuery::default()).unwrap().total, 0);
    for folder in ["audio", "recordings"] {
        assert_eq!(std::fs::read_dir(ours.join(folder)).unwrap().count(), 0, "{folder}");
    }
    other.execute_batch("DROP TRIGGER full").unwrap();
    assert_eq!(store.import_v1(&v1).unwrap().recordings, 3);
    assert!(everything(v1.parent().unwrap()) == before, "v1 changed");
}

#[test]
fn import_of_a_missing_file_fails_without_creating_it() {
    let tmp = tempfile::tempdir().unwrap();
    let store = Store::open_in_memory().unwrap();
    let missing = tmp.path().join(".VoiceFlow/VoiceFlow.db");
    assert!(store.import_v1(&missing).is_err());
    assert!(!missing.exists());
    assert_eq!(store.meta("migrated_from_v1").unwrap(), None);
}
