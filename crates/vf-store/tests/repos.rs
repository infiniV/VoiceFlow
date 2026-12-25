use std::path::{Path, PathBuf};
use vf_core::*;
use vf_store::Store;

fn dictation(created_at: &str, pasted: &str) -> DictationRecord {
    DictationRecord {
        id: None,
        created_at: created_at.into(),
        app: Some(AppId("foot".into())),
        raw: format!("um {pasted}"),
        after_rules: pasted.into(),
        after_llm: Some(format!("{pasted}.")),
        pasted: pasted.into(),
        fin: None,
        edit_rate: None,
        audio_ms: 1500,
        stt_model: ModelId("cohere-2-nano-q8".into()),
        llm_model: Some("llama".into()),
        t_stt_ms: 120,
        t_tail_ms: 40,
        t_rules_ms: 2,
        t_llm_ms: Some(300),
        t_paste_ms: 18,
        delivery: Delivery::Pasted { method: InjectMethod::VirtualKeyboard },
        saved: false,
        outcome: Some(Outcome::Delivered),
        ended_at: None,
        has_audio: false,
        pauses: vec![Pause { word: 1, at_ms: 700 }],
        sent_to: SentTo::Service("Groq".into()),
    }
}

fn touch(dir: &Path, name: &str) -> PathBuf {
    let p = dir.join(name);
    std::fs::write(&p, b"RIFF").unwrap();
    p
}

#[test]
fn store_is_send_and_sync() {
    fn check<T: Send + Sync>() {}
    check::<Store>();
}

#[test]
fn open_creates_wal_schema_and_reopens() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("nested/voiceflow.db");
    {
        let s = Store::open(&path).unwrap();
        assert_eq!(s.meta("k").unwrap(), None);
        s.set_meta("k", "v1").unwrap();
        s.set_meta("k", "v2").unwrap();
    }
    let s = Store::open(&path).unwrap();
    assert_eq!(s.meta("k").unwrap().as_deref(), Some("v2"));
    drop(s);
    let raw = rusqlite::Connection::open(&path).unwrap();
    let v: i64 = raw.query_row("PRAGMA user_version", [], |r| r.get(0)).unwrap();
    let mode: String = raw.query_row("PRAGMA journal_mode", [], |r| r.get(0)).unwrap();
    assert_eq!((v, mode.as_str()), (vf_store::SCHEMA_VERSION, "wal"));
    assert_eq!(vf_store::SCHEMA_VERSION, 6);
}

#[test]
fn newer_schema_is_refused() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("voiceflow.db");
    rusqlite::Connection::open(&path).unwrap().pragma_update(None, "user_version", 99).unwrap();
    let err = Store::open(&path).err().expect("must refuse").to_string();
    assert!(err.contains("newer"), "{err}");
}

#[test]
fn settings_round_trip() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("voiceflow.db");
    let s = Store::open(&path).unwrap();
    assert_eq!(s.load_settings().unwrap().0, Settings::default());
    let mut doc = Settings::default();
    doc.ui.theme = Theme::Dark;
    doc.history.retention = Retention::Days7;
    doc.hotkeys.toggle = Some("Ctrl+Shift+F9".parse().unwrap());
    doc.text.cleanup.provider = Some(ProviderId("groq".into()));
    s.save_settings(&doc).unwrap();
    doc.output.prepend_space = true;
    s.save_settings(&doc).unwrap();
    drop(s);
    assert_eq!(Store::open(&path).unwrap().load_settings().unwrap().0, doc);
}

#[test]
fn dictation_round_trip_fin_and_delete_with_audio() {
    let dir = tempfile::tempdir().unwrap();
    let s = Store::open(&dir.path().join("voiceflow.db")).unwrap();
    let audio = touch(dir.path(), "a.wav");
    let d = dictation("2026-12-24T10:00:00Z", "hello brave new world");
    let id = s.insert_dictation(&d, Some(&audio)).unwrap();
    let back = s.dictation(id).unwrap().unwrap();
    assert_eq!(back, DictationRecord { id: Some(id), has_audio: true, ..d.clone() });
    assert_eq!(s.dictation_audio(id).unwrap(), Some(audio.clone()));

    let mut bare = dictation("2026-12-24T11:00:00Z", "second");
    bare.app = None;
    bare.after_llm = None;
    bare.llm_model = None;
    bare.t_llm_ms = None;
    bare.delivery = Delivery::Copied { reason: "no injector".into() };
    let id2 = s.insert_dictation(&bare, None).unwrap();
    assert_eq!(s.dictation(id2).unwrap().unwrap(), DictationRecord { id: Some(id2), ..bare });
    assert_eq!(s.last_dictation().unwrap().unwrap().id, Some(id2));
    assert_eq!(s.dictation_audio(id2).unwrap(), None);

    s.set_fin(id, "hello brave old world", 0.25).unwrap();
    let back = s.dictation(id).unwrap().unwrap();
    assert_eq!((back.fin.as_deref(), back.edit_rate), (Some("hello brave old world"), Some(0.25)));
    assert_eq!(s.recent_edit_rates(10).unwrap(), vec![0.25]);
    assert!(s.set_fin(DictationId(999), "x", 0.0).is_err());

    s.insert_correction(&CorrectionEvent {
        dictation: id,
        via: EntrySource::HistoryEdit,
        pasted: d.pasted.clone(),
        fin: "hello brave old world".into(),
        ops: vec![EditOp::Sub { from: "new".into(), to: "old".into(), at: 2 }],
        edit_distance_words: 1,
        edit_rate: 0.25,
        stage: Stage::Stt,
        created_at: "2026-12-24T10:01:00Z".into(),
    })
    .unwrap();
    s.delete_dictation(id).unwrap();
    assert_eq!(s.dictation(id).unwrap(), None);
    assert!(!audio.exists(), "audio deleted with the row");
    assert!(s.corrections(10).unwrap().is_empty(), "corrections cascade");
    s.delete_dictation(id).unwrap();
}

#[test]
fn history_search_pages_and_tracks_edits() {
    let s = Store::open_in_memory().unwrap();
    let texts = [
        "deploy the kubernetes cluster",
        "lunch at noon",
        "kubernetes pods are pending",
        "write the quarterly report",
        "Kubernetes upgrade tonight",
    ];
    let ids: Vec<_> = texts
        .iter()
        .enumerate()
        .map(|(i, t)| s.insert_dictation(&dictation(&format!("2026-12-2{i}T09:00:00Z"), t), None).unwrap())
        .collect();

    let all = s.list_dictations(&HistoryQuery::default()).unwrap();
    assert_eq!(all.total, 5);
    assert_eq!(
        all.items.iter().map(|d| d.id.unwrap()).collect::<Vec<_>>(),
        ids.iter().rev().copied().collect::<Vec<_>>()
    );

    let q = |search: &str, offset, limit| {
        s.list_dictations(&HistoryQuery { search: Some(search.into()), offset, limit }).unwrap()
    };
    let hits = q("kubernetes", 0, 0);
    assert_eq!(hits.total, 3);
    assert_eq!(hits.items.iter().map(|d| d.id.unwrap()).collect::<Vec<_>>(), vec![ids[4], ids[2], ids[0]]);
    let page = q("kube", 1, 1);
    assert_eq!((page.total, page.items.len(), page.items[0].id), (3, 1, Some(ids[2])));
    assert_eq!(q("kubernetes pending", 0, 10).total, 1);
    assert_eq!(q("\"OR NOT* ( ", 0, 10).total, 0, "FTS syntax in user text is quoted, not parsed");
    assert_eq!(q(" ?! ", 0, 10).total, 0);
    assert_eq!(s.list_dictations(&HistoryQuery { search: Some("   ".into()), offset: 0, limit: 2 }).unwrap().total, 5);

    s.set_fin(ids[1], "lunch at one with kubernetes folks", 0.4).unwrap();
    assert_eq!(q("kubernetes", 0, 0).total, 4, "fin is indexed");
    s.set_fin(ids[1], "lunch at one", 0.2).unwrap();
    assert_eq!(q("kubernetes", 0, 0).total, 3, "old fin leaves the index");
    s.delete_dictation(ids[0]).unwrap();
    assert_eq!(q("kubernetes", 0, 0).total, 2, "deleted rows leave the index");
}

#[test]
fn retention_deletes_old_rows_and_their_audio() {
    let dir = tempfile::tempdir().unwrap();
    let s = Store::open(&dir.path().join("voiceflow.db")).unwrap();
    let now = "2026-12-24T12:00:00+05:00";
    let rows = [
        ("2026-09-01T12:00:00Z", "a100", true),
        ("2026-11-14T12:00:00+05:00", "a40", true),
        ("2026-11-20T09:00:00", "v1 local 34d", false),
        ("2026-12-14T12:00:00Z", "a10", true),
        ("2026-12-23T12:00:00Z", "a1", true),
    ];
    let mut files = Vec::new();
    for (at, name, with_audio) in rows {
        let audio = with_audio.then(|| touch(dir.path(), &format!("{name}.wav")));
        s.insert_dictation(&dictation(at, name), audio.as_deref()).unwrap();
        files.push(audio);
    }
    assert!(s.apply_retention(Retention::Forever, now).unwrap().is_empty());
    assert_eq!(s.list_dictations(&HistoryQuery::default()).unwrap().total, 5);

    let mut gone = s.apply_retention(Retention::Days30, now).unwrap();
    gone.sort();
    let mut want = vec![files[0].clone().unwrap(), files[1].clone().unwrap()];
    want.sort();
    assert_eq!(gone, want);
    assert!(want.iter().all(|p| !p.exists()));
    assert!(files[3].as_ref().unwrap().exists() && files[4].as_ref().unwrap().exists());
    let left: Vec<String> =
        s.list_dictations(&HistoryQuery::default()).unwrap().items.into_iter().map(|d| d.pasted).collect();
    assert_eq!(left, vec!["a1", "a10"], "the audio-less v1 row is deleted too");

    let gone = s.apply_retention(Retention::Days7, now).unwrap();
    assert_eq!(gone, vec![files[3].clone().unwrap()]);
    assert_eq!(s.list_dictations(&HistoryQuery::default()).unwrap().total, 1);
    assert_eq!(s.list_dictations(&HistoryQuery { search: Some("a10".into()), ..Default::default() }).unwrap().total, 0);
    assert!(s.apply_retention(Retention::Days7, "not a date").is_err());
}

#[test]
fn set_saved_round_trips() {
    let s = Store::open_in_memory().unwrap();
    let id = s.insert_dictation(&dictation("2026-12-01T00:00:00Z", "keep me"), None).unwrap();
    assert!(!s.dictation(id).unwrap().unwrap().saved);
    s.set_saved(id, true).unwrap();
    assert!(s.dictation(id).unwrap().unwrap().saved);
    assert!(s.list_dictations(&HistoryQuery::default()).unwrap().items[0].saved);
    s.set_saved(id, false).unwrap();
    assert!(!s.dictation(id).unwrap().unwrap().saved);
    assert!(s.set_saved(DictationId(999), true).is_err());
    let starred = DictationRecord { saved: true, ..dictation("2026-12-02T00:00:00Z", "born saved") };
    let id2 = s.insert_dictation(&starred, None).unwrap();
    assert!(s.dictation(id2).unwrap().unwrap().saved);
}

#[test]
fn retention_skips_saved() {
    let dir = tempfile::tempdir().unwrap();
    let s = Store::open(&dir.path().join("voiceflow.db")).unwrap();
    let now = "2026-12-24T12:00:00Z";
    let old_saved_audio = touch(dir.path(), "old-saved.wav");
    let old_saved =
        s.insert_dictation(&dictation("2026-09-01T12:00:00Z", "old saved"), Some(&old_saved_audio)).unwrap();
    s.set_saved(old_saved, true).unwrap();
    let old_audio = touch(dir.path(), "old.wav");
    s.insert_dictation(&dictation("2026-09-02T12:00:00Z", "old"), Some(&old_audio)).unwrap();
    s.insert_dictation(&dictation("2026-12-23T12:00:00Z", "new"), None).unwrap();

    let gone = s.apply_retention(Retention::Days7, now).unwrap();
    assert_eq!(gone, vec![old_audio.clone()]);
    assert!(!old_audio.exists() && old_saved_audio.exists());
    let left: Vec<String> =
        s.list_dictations(&HistoryQuery::default()).unwrap().items.into_iter().map(|d| d.pasted).collect();
    assert_eq!(left, vec!["new", "old saved"]);
}

#[test]
fn retention_preview_counts_match_apply() {
    let now = "2026-12-24T12:00:00Z";
    let rows = [
        ("2026-09-01T12:00:00Z", false),
        ("2026-09-15T12:00:00Z", true),
        ("2026-11-10T12:00:00Z", false),
        ("2026-12-10T12:00:00Z", false),
        ("2026-12-20T12:00:00Z", true),
        ("2026-12-23T12:00:00Z", false),
    ];
    for r in [Retention::Forever, Retention::Days90, Retention::Days30, Retention::Days7] {
        let s = Store::open_in_memory().unwrap();
        for (i, (at, saved)) in rows.iter().enumerate() {
            let id = s.insert_dictation(&dictation(at, &format!("row {i}")), None).unwrap();
            s.set_saved(id, *saved).unwrap();
        }
        let before = s.list_dictations(&HistoryQuery::default()).unwrap().total;
        let n = s.retention_preview(r, now).unwrap();
        s.apply_retention(r, now).unwrap();
        let after = s.list_dictations(&HistoryQuery::default()).unwrap().total;
        assert_eq!(u64::from(n), before - after, "{r:?}");
    }
    let s = Store::open_in_memory().unwrap();
    for (at, _) in rows {
        s.insert_dictation(&dictation(at, "x"), None).unwrap();
    }
    assert_eq!(s.retention_preview(Retention::Days30, now).unwrap(), 3);
    assert_eq!(s.retention_preview(Retention::Forever, now).unwrap(), 0);
    assert!(s.retention_preview(Retention::Days7, "not a date").is_err());
}

#[test]
fn stats_count_words_today_and_median_latency() {
    let s = Store::open_in_memory().unwrap();
    assert_eq!(s.stats("2026-12-24").unwrap(), Stats::default());
    let mut a = dictation("2026-12-23T09:00:00Z", "one two three");
    (a.t_tail_ms, a.t_rules_ms, a.t_paste_ms) = (100, 0, 0);
    let mut b = dictation("2026-12-24T09:00:00Z", "four five");
    (b.t_tail_ms, b.t_rules_ms, b.t_paste_ms) = (10, 10, 10);
    let mut c = dictation("2026-12-24T10:00:00+05:00", "six");
    (c.t_tail_ms, c.t_rules_ms, c.t_paste_ms) = (50, 5, 5);
    for d in [&a, &b, &c] {
        s.insert_dictation(d, None).unwrap();
    }
    let st = s.stats("2026-12-24T23:00:00Z").unwrap();
    assert_eq!(
        st,
        Stats { dictations: 3, words: 6, audio_ms: 4500, words_today: 3, release_to_paste_p50_ms: Some(60) }
    );
    s.insert_dictation(&dictation("2026-12-24T11:00:00Z", "seven"), None).unwrap();
    assert_eq!(s.stats("2026-12-24").unwrap().release_to_paste_p50_ms, Some(60), "even count averages the middle two");
}

fn entry(term: &str) -> DictionaryEntry {
    DictionaryEntry {
        id: EntryId(0),
        term: term.into(),
        heard_as: vec!["cuber netties".into(), "cube ernetes".into()],
        kind: EntryKind::Replacement,
        expansion: Some("k8s".into()),
        apps: vec![AppId("code".into())],
        source: EntrySource::FixLast,
        status: EntryStatus::Candidate,
        stt_bias: true,
        case_sensitive: false,
        hits: 3,
        misses: 1,
        created_at: "2026-12-24T09:00:00Z".into(),
        last_used_at: None,
    }
}

fn rule(entry: Option<EntryId>, pattern: &str, priority: i32) -> ReplacementRule {
    ReplacementRule {
        id: 0,
        entry,
        pattern: pattern.into(),
        mode: MatchMode::WordCi,
        replace: "Kubernetes".into(),
        apps: vec![],
        priority,
        phase: RulePhase::Both,
        status: EntryStatus::Active,
        hit_count: 0,
        last_hit_at: None,
    }
}

#[test]
fn dictionary_and_rules_round_trip() {
    let s = Store::open_in_memory().unwrap();
    let e = entry("Kubernetes");
    let id = s.upsert_entry(&e).unwrap();
    assert_eq!(s.dictionary().unwrap(), vec![DictionaryEntry { id, ..e.clone() }]);
    assert!(s.upsert_entry(&e).is_err(), "UNIQUE(term, kind)");
    let mut vocab = entry("Kubernetes");
    vocab.kind = EntryKind::Vocab;
    vocab.expansion = None;
    vocab.stt_bias = false;
    vocab.case_sensitive = true;
    let vid = s.upsert_entry(&vocab).unwrap();

    let mut changed = DictionaryEntry { id, ..e.clone() };
    changed.heard_as.push("koobernetes".into());
    changed.last_used_at = Some("2026-12-24T10:00:00Z".into());
    changed.kind = EntryKind::Snippet;
    changed.source = EntrySource::Import;
    assert_eq!(s.upsert_entry(&changed).unwrap(), id);
    s.set_entry_status(id, EntryStatus::Active).unwrap();
    changed.status = EntryStatus::Active;
    assert_eq!(s.dictionary().unwrap(), vec![changed, DictionaryEntry { id: vid, ..vocab }]);
    assert!(s.set_entry_status(EntryId(999), EntryStatus::Rejected).is_err());
    assert!(s.upsert_entry(&DictionaryEntry { id: EntryId(999), ..e }).is_err());

    let r1 = rule(Some(id), "cuber netties", 1);
    let r1_id = s.upsert_rule(&r1).unwrap();
    let mut r2 = rule(None, "kube", 5);
    r2.mode = MatchMode::Exact;
    r2.phase = RulePhase::PostLlm;
    r2.apps = vec![AppId("foot".into())];
    r2.status = EntryStatus::Candidate;
    let r2_id = s.upsert_rule(&r2).unwrap();
    let r2 = ReplacementRule { id: r2_id, ..r2 };
    let mut r1 = ReplacementRule { id: r1_id, ..r1 };
    assert_eq!(s.rules().unwrap(), vec![r2.clone(), r1.clone()], "priority order");

    s.record_rule_hits(&[r1_id, r1_id], "2026-12-24T11:00:00Z").unwrap();
    r1.hit_count = 2;
    r1.last_hit_at = Some("2026-12-24T11:00:00Z".into());
    assert_eq!(s.rules().unwrap()[1], r1);
    r1.mode = MatchMode::Exact;
    r1.phase = RulePhase::PostStt;
    r1.priority = 9;
    s.upsert_rule(&r1).unwrap();
    assert_eq!(s.rules().unwrap(), vec![r1, r2.clone()]);

    s.delete_entry(id).unwrap();
    assert_eq!(s.rules().unwrap(), vec![r2], "rules made from an entry go with it");
    assert_eq!(s.dictionary().unwrap().len(), 1);
}

fn heard(s: &Store) -> Vec<(String, String, EntryStatus)> {
    s.rules().unwrap().into_iter().map(|r| (r.pattern, r.replace, r.status)).collect()
}

#[test]
fn saving_a_word_keeps_one_rule_per_heard_form() {
    let s = Store::open_in_memory().unwrap();
    let mut e = entry("Kubernetes");
    e.status = EntryStatus::Active;
    e.heard_as = vec!["cuber netties".into(), " Cuber Netties ".into(), "".into(), "cube ernetes".into()];
    let mut e = s.save_entry(&e).unwrap();
    assert_eq!(e.heard_as, ["cuber netties", "cube ernetes"]);
    let kept = s.rules().unwrap()[1].clone();
    s.record_rule_hits(&[kept.id], "now").unwrap();

    e.heard_as = vec!["Cube Ernetes".into()];
    e.term = "K8s".into();
    s.save_entry(&e).unwrap();
    let rules = s.rules().unwrap();
    assert_eq!(heard(&s), [("Cube Ernetes".into(), "K8s".into(), EntryStatus::Active)], "the removed form is gone");
    assert_eq!((rules[0].id, rules[0].hit_count), (kept.id, 1), "the kept form is the same rule");

    e.heard_as.clear();
    s.save_entry(&e).unwrap();
    assert!(s.rules().unwrap().is_empty());
}

#[test]
fn saving_a_word_leaves_open_suggestions_and_typing_one_in_accepts_it() {
    let s = Store::open_in_memory().unwrap();
    let mut e = entry("Kubernetes");
    e.status = EntryStatus::Active;
    e.heard_as.clear();
    let mut e = s.save_entry(&e).unwrap();
    s.upsert_rule(&ReplacementRule { status: EntryStatus::Candidate, ..rule(Some(e.id), "cooper net ease", 0) })
        .unwrap();
    s.save_entry(&e).unwrap();
    assert_eq!(s.suggestions().unwrap().len(), 1);
    e.heard_as.push("cooper net ease".into());
    s.save_entry(&e).unwrap();
    assert!(s.suggestions().unwrap().is_empty());
    assert_eq!(heard(&s), [("cooper net ease".into(), "Kubernetes".into(), EntryStatus::Active)]);
}

#[test]
fn typing_in_a_suggested_word_takes_over_its_entry() {
    let s = Store::open_in_memory().unwrap();
    let id = s.upsert_entry(&entry("Kubernetes")).unwrap();
    s.upsert_rule(&ReplacementRule { status: EntryStatus::Candidate, ..rule(Some(id), "cuber netties", 0) }).unwrap();
    let mut typed = entry("Kubernetes");
    typed.status = EntryStatus::Active;
    typed.source = EntrySource::Manual;
    typed.heard_as.clear();
    assert_eq!(s.save_entry(&typed).unwrap().id, id);
    assert_eq!(s.dictionary().unwrap().len(), 1);
    assert_eq!(s.suggestions().unwrap().len(), 1, "its heard form still waits for a yes");
}

#[test]
fn a_snippet_is_said_by_its_name() {
    let s = Store::open_in_memory().unwrap();
    let mut e = entry("my address");
    e.kind = EntryKind::Snippet;
    e.expansion = Some("12 Harbour Street".into());
    e.heard_as = vec![];
    let saved = s.save_entry(&e).unwrap();
    let rules = s.rules().unwrap();
    assert_eq!(rules.len(), 1);
    assert_eq!((rules[0].pattern.as_str(), rules[0].replace.as_str()), ("my address", "12 Harbour Street"));
    assert_eq!(rules[0].phase, RulePhase::PostStt);
    assert_eq!(s.save_entry(&saved).unwrap().heard_as, ["my address"], "saving it twice adds nothing");
    assert_eq!(s.rules().unwrap().len(), 1);
}

#[test]
fn a_suggestion_is_answered_once() {
    let s = Store::open_in_memory().unwrap();
    let id = s.upsert_entry(&entry("Kubernetes")).unwrap();
    for heard in ["cuber netties", "cube ernetes"] {
        s.upsert_rule(&ReplacementRule { status: EntryStatus::Candidate, ..rule(Some(id), heard, 0) }).unwrap();
    }
    let open = s.suggestions().unwrap();
    assert_eq!(open.iter().map(|x| x.heard.as_str()).collect::<Vec<_>>(), ["cube ernetes", "cuber netties"]);
    assert_eq!((open[0].entry, open[0].term.as_str()), (id, "Kubernetes"));
    let e = s.answer_suggestion(open[0].id, false).unwrap();
    assert_eq!((e.status, e.heard_as), (EntryStatus::Candidate, vec!["cuber netties".to_string()]));
    assert!(s.answer_suggestion(open[0].id, true).is_err(), "already answered");
    let e = s.answer_suggestion(open[1].id, true).unwrap();
    assert_eq!((e.status, e.heard_as), (EntryStatus::Active, vec!["cuber netties".to_string()]));

    s.set_entry_status(id, EntryStatus::Rejected).unwrap();
    assert!(s.rules().unwrap().iter().all(|r| r.status == EntryStatus::Rejected));
    s.set_entry_status(id, EntryStatus::Active).unwrap();
    let active: Vec<_> = heard(&s).into_iter().filter(|r| r.2 == EntryStatus::Active).map(|r| r.0).collect();
    assert_eq!(active, ["cuber netties"], "restoring a word does not revive a refused form");
}

/// SQLite reads the time zone from the process, so the check runs in a child 13 hours ahead of UTC.
#[test]
fn today_is_the_users_day_not_the_utc_day() {
    const CHILD: &str = "VF_TEST_LOCAL_DAY";
    if std::env::var_os(CHILD).is_none() {
        let out = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--exact", "today_is_the_users_day_not_the_utc_day"])
            .env(CHILD, "1")
            .env("TZ", "AAA-13")
            .output()
            .unwrap();
        assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stdout));
        return;
    }
    let s = Store::open_in_memory().unwrap();
    s.insert_dictation(&dictation("2026-12-24T10:59:00.000Z", "late last night"), None).unwrap();
    s.insert_dictation(&dictation("2026-12-24T11:01:00.000Z", "just past midnight today"), None).unwrap();
    s.insert_dictation(&dictation("2026-12-25T01:00:00.000Z", "same day"), None).unwrap();
    s.insert_dictation(
        &DictationRecord { pasted: String::new(), ..dictation("2026-12-25T02:00:00.000Z", "never landed") },
        None,
    )
    .unwrap();
    assert_eq!(s.stats("2026-12-24T23:30:00.000Z").unwrap().words_today, 6);
}

#[test]
fn corrections_round_trip_newest_first() {
    let s = Store::open_in_memory().unwrap();
    let d = s.insert_dictation(&dictation("2026-12-24T09:00:00Z", "a b c"), None).unwrap();
    let mk = |i: u32, stage| CorrectionEvent {
        dictation: d,
        via: EntrySource::FixLast,
        pasted: "a b c".into(),
        fin: format!("a b c{i}"),
        ops: vec![
            EditOp::Ins { to: "x".into(), at: i },
            EditOp::Del { from: "b".into(), at: 1 },
            EditOp::Sub { from: "c".into(), to: format!("c{i}"), at: 2 },
        ],
        edit_distance_words: i,
        edit_rate: 0.5,
        stage,
        created_at: format!("2026-12-24T09:0{i}:00Z"),
    };
    let (c1, c2, c3) = (mk(1, Stage::Stt), mk(2, Stage::Rules), mk(3, Stage::Llm));
    for c in [&c1, &c2, &c3] {
        s.insert_correction(c).unwrap();
    }
    assert_eq!(s.corrections(2).unwrap(), vec![c3.clone(), c2.clone()]);
    assert_eq!(s.corrections(10).unwrap(), vec![c3, c2, c1]);
}

#[test]
fn providers_round_trip() {
    let s = Store::open_in_memory().unwrap();
    let mut groq = Provider {
        id: ProviderId("groq".into()),
        kind: ProviderKind::OpenAiCompatible,
        name: "Groq".into(),
        base_url: "https://api.groq.com/openai/v1".into(),
        default_model: None,
    };
    let claude = Provider {
        id: ProviderId("anthropic".into()),
        kind: ProviderKind::Anthropic,
        name: "Anthropic".into(),
        base_url: "https://api.anthropic.com".into(),
        default_model: Some("claude-haiku-5-5".into()),
    };
    s.upsert_provider(&groq).unwrap();
    s.upsert_provider(&claude).unwrap();
    groq.default_model = Some("llama".into());
    groq.base_url = "http://proxy/v1".into();
    s.upsert_provider(&groq).unwrap();
    assert_eq!(s.providers().unwrap(), vec![claude.clone(), groq]);
    s.delete_provider(&ProviderId("groq".into())).unwrap();
    assert_eq!(s.providers().unwrap(), vec![claude]);
}

fn recording(title: &str, created_at: &str) -> Recording {
    Recording {
        id: RecordingId(0),
        title: Some(title.into()),
        audio_path: PathBuf::from(format!("/rec/{title}.wav")),
        duration_ms: 60_000,
        channels: 2,
        sources: vec![DeviceKind::Mic, DeviceKind::Loopback],
        state: RecordingState::Recording,
        transcript: JobState::Running { progress: 0.5 },
        summary: JobState::Failed { error: "timeout".into() },
        summary_text: None,
        notes: Some("notes".into()),
        created_at: created_at.into(),
        updated_at: created_at.into(),
        imported_from_v1: false,
    }
}

#[test]
fn recordings_and_segments_round_trip() {
    let s = Store::open_in_memory().unwrap();
    let a = recording("standup", "2026-12-23T09:00:00Z");
    let mut b = recording("retro", "2026-12-24T09:00:00Z");
    b.title = None;
    b.channels = 1;
    b.sources = vec![DeviceKind::Loopback];
    b.state = RecordingState::Recovered;
    b.transcript = JobState::Queued;
    b.summary = JobState::Idle;
    b.notes = None;
    b.imported_from_v1 = true;
    let a_id = s.insert_recording(&Recording { id: RecordingId(77), ..a.clone() }).unwrap();
    let b_id = s.insert_recording(&b).unwrap();
    assert_ne!(a_id, RecordingId(77));
    let mut a = Recording { id: a_id, ..a };
    let b = Recording { id: b_id, ..b };
    assert_eq!(s.recording(a_id).unwrap().as_ref(), Some(&a));
    assert_eq!(s.recordings().unwrap(), vec![b.clone(), a.clone()]);

    a.state = RecordingState::Finished;
    a.transcript = JobState::Done;
    a.summary = JobState::Done;
    a.summary_text = Some("## TL;DR".into());
    a.title = Some("Standup".into());
    a.duration_ms = 61_234;
    a.updated_at = "2026-12-23T10:00:00Z".into();
    s.update_recording(&a).unwrap();
    assert_eq!(s.recording(a_id).unwrap(), Some(a.clone()));
    assert!(s.update_recording(&Recording { id: RecordingId(999), ..a.clone() }).is_err());

    let segs = vec![
        MeetingSegment { start_ms: 2000, end_ms: 3000, speaker: Speaker::Them, text: "hi".into() },
        MeetingSegment { start_ms: 0, end_ms: 1500, speaker: Speaker::Me, text: "hello".into() },
        MeetingSegment { start_ms: 3100, end_ms: 4000, speaker: Speaker::Unknown, text: "ok".into() },
    ];
    s.set_segments(a_id, &segs).unwrap();
    assert_eq!(s.segments(a_id).unwrap(), vec![segs[1].clone(), segs[0].clone(), segs[2].clone()]);
    s.set_segments(a_id, &segs[2..]).unwrap();
    assert_eq!(s.segments(a_id).unwrap(), vec![segs[2].clone()]);
    assert!(s.segments(b_id).unwrap().is_empty());

    s.delete_recording(a_id).unwrap();
    assert_eq!(s.recording(a_id).unwrap(), None);
    assert!(s.segments(a_id).unwrap().is_empty(), "segments cascade");
    assert_eq!(s.recordings().unwrap(), vec![b]);
}

/// Rows and settings as the build before the 2.0 removals wrote them: typed delivery, fuzzy rules, a prompt library.
#[test]
fn data_from_before_the_removals_still_loads() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("voiceflow.db");
    let s = Store::open(&path).unwrap();
    let id = s.insert_dictation(&dictation("2026-12-01T10:00:00.000Z", "old text"), None).unwrap();
    s.upsert_rule(&rule(None, "kube", 1)).unwrap();
    let raw = rusqlite::Connection::open(&path).unwrap();
    raw.execute("UPDATE dictations SET delivery = '{\"Typed\":{\"method\":\"VirtualKeyboard\"}}'", []).unwrap();
    raw.execute("UPDATE rules SET mode = replace(mode, 'WordCi', 'Fuzzy')", []).unwrap();
    let old = r#"{"output":{"mode":"Type"},"text":{"cleanup":{"prompt":"a","prompts":[{"id":"a","name":"A","template":"Be brief"}]}}}"#;
    raw.execute("INSERT OR REPLACE INTO settings (id, json) VALUES (1, ?1)", [old]).unwrap();
    drop(raw);

    let page = s.list_dictations(&HistoryQuery { search: None, offset: 0, limit: 0 }).unwrap();
    assert_eq!(page.items[0].id, Some(id));
    assert_eq!(page.items[0].delivery, Delivery::Pasted { method: InjectMethod::VirtualKeyboard });
    assert_eq!(s.rules().unwrap()[0].mode, MatchMode::WordCi);
    for settings in [s.load_settings().unwrap().0, vf_store::read_settings(&path).unwrap().unwrap()] {
        assert_eq!(settings.output.mode, OutputMode::Paste);
        assert_eq!(settings.text.cleanup.instruction, "Be brief");
    }
}

const NOW: &str = "2026-12-24T12:00:00Z";

/// Begins a take whose audio file exists, as the app does at key down.
fn begin(s: &Store, dir: &Path, uid: &str, created_at: &str) -> (DictationRecord, PathBuf) {
    let audio = PathBuf::from(format!("{uid}.wav"));
    let file = touch(dir, &format!("{uid}.wav"));
    let mut d = DictationRecord { raw: String::new(), outcome: None, ..dictation(created_at, "") };
    let language = Language::Code("de".into());
    d.id = Some(s.begin_take(&vf_store::NewTake { uid, audio: &audio, language: &language, record: &d }).unwrap());
    (d, file)
}

fn end(s: &Store, d: &mut DictationRecord, text: &str, outcome: Outcome, at: &str) {
    (d.raw, d.pasted) = (text.into(), text.into());
    (d.outcome, d.ended_at) = (Some(outcome), Some(at.into()));
    s.finish_take(d).unwrap();
}

#[test]
fn a_take_has_a_row_before_it_ends_and_keeps_a_star_given_meanwhile() {
    let dir = tempfile::tempdir().unwrap();
    let s = Store::open(&dir.path().join("voiceflow.db")).unwrap();
    let (mut d, file) = begin(&s, dir.path(), "a", NOW);
    let id = d.id.unwrap();
    assert_eq!(s.unfinished_takes().unwrap().len(), 1);
    assert_eq!(s.take_by_uid("a").unwrap().unwrap().id, Some(id));
    assert_eq!(s.take_language(id).unwrap(), Some(Language::Code("de".into())));
    assert_eq!(s.dictation_audio(id).unwrap(), Some(file.canonicalize().unwrap()));
    assert_eq!(s.last_dictation().unwrap(), None, "there is no text to paste yet");
    assert_eq!(s.stats(NOW).unwrap().dictations, 0);
    assert!(s.apply_retention(Retention::Days7, "2027-12-24T12:00:00Z").unwrap().is_empty());

    s.set_saved(id, true).unwrap();
    end(&s, &mut d, "hello there", Outcome::Kept { why: Kept::Quiet }, NOW);
    assert!(s.unfinished_takes().unwrap().is_empty());
    let back = s.last_dictation().unwrap().unwrap();
    assert_eq!(back, DictationRecord { saved: true, has_audio: true, ..d });
    let q = HistoryQuery { search: Some("hello".into()), ..Default::default() };
    assert_eq!(s.list_dictations(&q).unwrap().total, 1, "the text is searchable");
}

#[test]
fn a_takes_loudness_and_pauses_survive_a_reopen() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("voiceflow.db");
    let s = Store::open(&path).unwrap();
    let (mut d, _) = begin(&s, dir.path(), "a", NOW);
    let id = d.id.unwrap();
    let levels: Vec<u8> = (0..=255).collect();
    d.pauses = vec![Pause { word: 2, at_ms: 9_300 }, Pause { word: 5, at_ms: 31_000 }];
    end(&s, &mut d, "one two three four five six", Outcome::Delivered, NOW);
    assert_eq!(s.levels(id).unwrap(), None);
    s.set_levels(id, &levels).unwrap();
    drop(s);
    let s = Store::open(&path).unwrap();
    assert_eq!(s.levels(id).unwrap(), Some(levels));
    assert_eq!(s.dictation(id).unwrap().unwrap().pauses, d.pauses);
    s.set_fin(id, "one two", 0.5).unwrap();
    assert_eq!(s.dictation(id).unwrap().unwrap().pauses, d.pauses, "a correction keeps the times");
}

#[test]
fn audio_goes_a_day_after_the_take_ended() {
    let dir = tempfile::tempdir().unwrap();
    let s = Store::open(&dir.path().join("voiceflow.db")).unwrap();
    let day_ago = "2026-12-23T11:59:00Z";
    let rows = [
        ("old", "text", Outcome::Delivered, day_ago),
        ("empty", "", Outcome::Empty { why: Empty::NoSpeech }, day_ago),
        ("starred", "", Outcome::Cancelled, day_ago),
        ("recent", "", Outcome::Failed { error: "boom".into() }, "2026-12-23T12:01:00Z"),
    ];
    let mut takes = Vec::new();
    for (uid, text, outcome, at) in rows {
        // Key down long ago: only the end of the take counts.
        let (mut d, file) = begin(&s, dir.path(), uid, "2026-12-01T00:00:00Z");
        end(&s, &mut d, text, outcome, at);
        takes.push((d.id.unwrap(), file));
    }
    let (_, running) = begin(&s, dir.path(), "running", "2026-12-01T00:00:00Z");
    let before_2 = touch(dir.path(), "before-2.wav");
    s.insert_dictation(&dictation("2026-12-01T00:00:00Z", "kept on purpose"), Some(&before_2)).unwrap();
    s.set_saved(takes[2].0, true).unwrap();

    assert_eq!(s.sweep_audio(NOW).unwrap().len(), 2);
    let left: Vec<bool> = takes.iter().map(|(_, f)| f.exists()).collect();
    assert_eq!(left, [false, false, true, true]);
    assert!(running.exists() && before_2.exists());
    assert!(!s.dictation(takes[0].0).unwrap().unwrap().has_audio);
    assert_eq!(s.dictation(takes[1].0).unwrap(), None, "no text and no audio: nothing to keep");
    assert!(s.sweep_audio(NOW).unwrap().is_empty());
}

/// v1 rows point into `~/.VoiceFlow`. Nothing the store does may delete a file outside its own folder.
#[test]
fn files_outside_the_data_folder_are_never_deleted() {
    let (home, data) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let s = Store::open(&data.path().join("voiceflow.db")).unwrap();
    let v1 = touch(home.path(), "v1.wav");
    let up = touch(home.path(), "up.wav");
    let sideways = Path::new("..").join(home.path().file_name().unwrap()).join("up.wav");
    #[cfg_attr(not(unix), allow(unused_mut, clippy::useless_vec, reason = "a link is added on Unix"))]
    let mut paths = vec![v1.clone(), data.path().join(&sideways), sideways];
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(home.path(), data.path().join("link")).unwrap();
        paths.push(PathBuf::from("link/v1.wav"));
    }
    let old =
        DictationRecord { ended_at: Some("2026-09-01T12:00:00Z".into()), ..dictation("2026-09-01T12:00:00Z", "old") };
    let add = || paths.iter().map(|p| s.insert_dictation(&old, Some(p)).unwrap()).collect::<Vec<_>>();

    add();
    assert!(s.sweep_audio(NOW).unwrap().is_empty());
    assert!(s.apply_retention(Retention::Days7, NOW).unwrap().is_empty());
    assert_eq!(s.list_dictations(&HistoryQuery::default()).unwrap().total, 0, "the rows go all the same");
    for id in add() {
        s.drop_audio(id).unwrap();
    }
    for id in add() {
        s.delete_dictation(id).unwrap();
    }
    assert!(v1.exists() && up.exists());
}

#[test]
fn a_row_with_an_unknown_outcome_does_not_hide_the_list() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("voiceflow.db");
    let s = Store::open(&path).unwrap();
    s.insert_dictation(&dictation(NOW, "one"), None).unwrap();
    rusqlite::Connection::open(&path).unwrap().execute("UPDATE dictations SET outcome = '\"Teleported\"'", []).unwrap();
    let page = s.list_dictations(&HistoryQuery::default()).unwrap();
    assert!(matches!(page.items[0].outcome, Some(Outcome::Failed { .. })));
}

/// VoiceFlow may be closed while a service rewrites a take. The row says where the text went all the same.
#[test]
fn where_a_text_goes_is_stored_before_the_take_ends() {
    let dir = tempfile::tempdir().unwrap();
    let s = Store::open(&dir.path().join("voiceflow.db")).unwrap();
    let mut d = dictation("2026-12-24T09:00:00Z", "hello");
    (d.sent_to, d.outcome) = (SentTo::Nobody, None);
    let [id, other] = [s.insert_dictation(&d, None).unwrap(), s.insert_dictation(&d, None).unwrap()];
    let to = SentTo::Service("Groq".into());
    s.set_sent_to(id, &to).unwrap();
    assert_eq!(s.dictation(id).unwrap().unwrap().sent_to, to);
    assert_eq!(s.dictation(other).unwrap().unwrap().sent_to, SentTo::Nobody);
}
