use crate::codec::{enc, path_text};
use crate::{ImportReport, Store, learning, meetings, save_settings};
use anyhow::{Context, ensure};
use rusqlite::{Connection, OpenFlags, OptionalExtension, params};
use std::collections::{HashMap, HashSet};
use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use vf_core::{
    Chord, ComputePref, DEFAULT_MODEL, Delivery, DeviceKind, Hotkeys, JobState, Language, MeetingSegment, ModelId,
    Provider, ProviderId, ProviderKind, RecordingState, Result, Retention, Settings, Speaker, Theme, remove_inside,
};

const MARKER: &str = "migrated_from_v1";

const V1_PRESETS: &[(&str, &str, &str)] = &[
    ("openai", "OpenAI", "https://api.openai.com/v1"),
    ("groq", "Groq", "https://api.groq.com/openai/v1"),
    ("openrouter", "OpenRouter", "https://openrouter.ai/api/v1"),
    ("ollama", "Ollama", "http://localhost:11434/v1"),
    ("custom", "Custom", ""),
];

const V1_DEFAULT_LLM_MODEL: &str = "llama3.2";

const V1_DEFAULT_LLM_PROMPT: &str = "You are a meeting-notes assistant. Read the transcript and produce a \
structured summary in Markdown with these sections, in this order:\n\n\
## TL;DR\nOne or two sentences.\n\n\
## Key topics\nBulleted list.\n\n\
## Decisions\nBulleted list.\n\n\
## Action items\nBulleted list. When an owner is mentioned, prefix with [Owner].\n\n\
## Open questions\nBulleted list. Omit the section if none.\n\n\
Transcript:\n{transcript}\n";

fn provider_id(preset: &str) -> ProviderId {
    ProviderId(preset.trim().to_ascii_lowercase())
}

fn uri_path(p: &Path) -> String {
    let s = p.to_string_lossy().replace('\\', "/");
    let mut out = String::with_capacity(s.len() + 1);
    if !s.starts_with('/') {
        out.push('/');
    }
    for b in s.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'~' | b'/' | b':' => out.push(b as char),
            _ => {
                let _ = write!(out, "%{b:02X}");
            }
        }
    }
    out
}

/// Opens `path` as a file nobody changes: SQLite takes no lock and makes no file beside it.
pub(crate) fn frozen(path: &Path) -> String {
    format!("file:{}?mode=ro&immutable=1", uri_path(path))
}

/// Opens v1 read-only and immutable, so SQLite takes no locks and creates no `-wal`, `-shm` or `-journal` file.
fn open_v1(path: &Path) -> Result<Connection> {
    ensure!(path.is_file(), "no v1 database at {}", path.display());
    let uri = frozen(path);
    let conn = Connection::open_with_flags(
        &uri,
        OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_URI | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )
    .with_context(|| format!("opening {uri}"))?;
    conn.pragma_update(None, "query_only", true)?;
    Ok(conn)
}

fn columns(v1: &Connection, table: &str) -> Result<HashSet<String>> {
    let mut stmt = v1.prepare(&format!("PRAGMA table_info({table})"))?;
    let cols = stmt.query_map([], |r| r.get::<_, String>(1))?.collect::<rusqlite::Result<_>>()?;
    Ok(cols)
}

fn pick(cols: &HashSet<String>, name: &str) -> String {
    if cols.contains(name) { name.to_string() } else { format!("NULL AS {name}") }
}

/// v1's audio files, copied into our folder: v1's name for one, and its new path relative to ours.
#[derive(Default)]
struct Copies(HashMap<String, PathBuf>);

impl Copies {
    /// A file v1 names and no longer has is left out, and its row comes without audio.
    fn make(v1: &Connection, from: &Path, to: &Path) -> Result<Copies> {
        let mut copies = Copies::default();
        let all = [("history", "audio"), ("recordings", "recordings")]
            .iter()
            .try_for_each(|(table, folder)| copies.add(v1, table, from, to, Path::new(folder)));
        if let Err(e) = all {
            copies.undo(to);
            return Err(e);
        }
        Ok(copies)
    }

    fn add(&mut self, v1: &Connection, table: &str, from: &Path, to: &Path, folder: &Path) -> Result<()> {
        if !columns(v1, table)?.contains("audio_relpath") {
            return Ok(());
        }
        std::fs::create_dir_all(to.join(folder))?;
        let mut stmt = v1.prepare(&format!("SELECT DISTINCT audio_relpath FROM {table} WHERE audio_relpath <> ''"))?;
        for rel in stmt.query_map([], |r| r.get::<_, String>(0))? {
            let rel = rel?;
            let src = from.join(&rel);
            let Some(name) = src.file_name().filter(|_| src.is_file()).map(|n| n.to_string_lossy().into_owned()) else {
                continue;
            };
            let mut dest = folder.join(format!("v1-{name}"));
            for n in 2.. {
                if !to.join(&dest).exists() {
                    break;
                }
                dest = folder.join(format!("v1-{n}-{name}"));
            }
            self.0.insert(rel, dest.clone());
            std::fs::copy(&src, to.join(&dest)).with_context(|| format!("copying {}", src.display()))?;
        }
        Ok(())
    }

    fn get(&self, rel: Option<String>) -> Option<String> {
        rel.and_then(|r| self.0.get(&r)).map(|p| path_text(p))
    }

    fn undo(&self, to: &Path) {
        for path in self.0.values() {
            if let Err(e) = remove_inside(to, path) {
                log::warn!("a half-made copy stays at {}: {e}", path.display());
            }
        }
    }
}

fn read_settings(v1: &Connection) -> Result<HashMap<String, String>> {
    if columns(v1, "settings")?.is_empty() {
        return Ok(HashMap::new());
    }
    let mut stmt = v1.prepare("SELECT key, value FROM settings")?;
    let kv = stmt.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?.collect::<rusqlite::Result<_>>()?;
    Ok(kv)
}

fn import_history(v1: &Connection, tx: &Connection, audio: &Copies, stt_model: &str) -> Result<u32> {
    let cols = columns(v1, "history")?;
    if cols.is_empty() {
        return Ok(0);
    }
    let sql = format!(
        "SELECT text, char_count, word_count, created_at, {}, {} FROM history ORDER BY id",
        pick(&cols, "audio_relpath"),
        pick(&cols, "audio_duration_ms"),
    );
    let delivery = enc(&Delivery::Copied { reason: "imported from v1".into() })?;
    let mut ins = tx.prepare(
        "INSERT INTO dictations (created_at, raw, after_rules, pasted, words, chars, audio_path, audio_ms, stt_model, \
         delivery) VALUES (?1, ?2, ?2, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
    )?;
    let mut stmt = v1.prepare(&sql)?;
    let mut rows = stmt.query([])?;
    let mut n = 0;
    while let Some(r) = rows.next()? {
        let text: String = r.get::<_, Option<String>>(0)?.unwrap_or_default();
        if !has_words(&text) {
            continue;
        }
        let chars = r.get::<_, Option<i64>>(1)?.unwrap_or(text.chars().count() as i64);
        let words = r.get::<_, Option<i64>>(2)?.unwrap_or(text.split_whitespace().count() as i64);
        let created_at: String = r.get(3)?;
        let audio_path = audio.get(r.get(4)?);
        let audio_ms = r.get::<_, Option<i64>>(5)?.unwrap_or(0);
        ins.execute(params![created_at, text, words, chars, audio_path, audio_ms, stt_model, delivery])?;
        n += 1;
    }
    Ok(n)
}

/// v1 saved a history row for every release, including the ones the model heard as "." or nothing at all.
fn has_words(text: &str) -> bool {
    text.chars().any(char::is_alphanumeric)
}

fn job_state(status: Option<&str>, error: Option<String>, what: &str) -> JobState {
    match status {
        Some("done") => JobState::Done,
        Some("error") => JobState::Failed { error: error.unwrap_or_else(|| format!("{what} failed in v1")) },
        _ => JobState::Idle,
    }
}

fn sources(json: Option<&str>) -> Vec<DeviceKind> {
    let names: Vec<String> = json.and_then(|j| serde_json::from_str(j).ok()).unwrap_or_default();
    names
        .iter()
        .filter_map(|n| match n.as_str() {
            "mic" => Some(DeviceKind::Mic),
            "loopback" => Some(DeviceKind::Loopback),
            _ => None,
        })
        .collect()
}

/// Returns (recordings, segments) imported.
fn import_recordings(v1: &Connection, tx: &Connection, audio: &Copies) -> Result<(u32, u32)> {
    let cols = columns(v1, "recordings")?;
    if cols.is_empty() {
        return Ok((0, 0));
    }
    let wanted = [
        "id",
        "title",
        "audio_relpath",
        "audio_duration_ms",
        "audio_sample_rate",
        "audio_channels",
        "sources",
        "language",
        "transcript_status",
        "transcript_error",
        "transcript_model",
        "summary",
        "summary_provider",
        "summary_status",
        "summary_error",
        "tags",
        "notes",
        "recorder_state",
        "created_at",
        "updated_at",
    ];
    let select: Vec<String> = wanted.iter().map(|c| pick(&cols, c)).collect();
    let sql = format!("SELECT {} FROM recordings ORDER BY id", select.join(", "));
    let mut ins = tx.prepare(
        "INSERT INTO recordings (id, title, audio_path, duration_ms, channels, sample_rate, sources, language, state, \
         transcript_state, transcript_model, summary, summary_state, summary_model, notes, tags, created_at, \
         updated_at, imported_from_v1) \
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17, ?18, 1)",
    )?;
    let mut taken = tx.prepare("SELECT 1 FROM recordings WHERE id = ?1")?;
    let v2_max: i64 = tx.query_row("SELECT COALESCE(MAX(id), 0) FROM recordings", [], |r| r.get(0))?;
    let v1_max: i64 = v1.query_row("SELECT COALESCE(MAX(id), 0) FROM recordings", [], |r| r.get(0))?;
    let mut next_free = v2_max.max(v1_max) + 1;
    let mut ids: HashMap<i64, i64> = HashMap::new();
    let mut stmt = v1.prepare(&sql)?;
    let mut rows = stmt.query([])?;
    while let Some(r) = rows.next()? {
        let old_id: i64 = r.get(0)?;
        let srcs = sources(r.get::<_, Option<String>>(6)?.as_deref());
        let channels = r.get::<_, Option<i64>>(5)?.unwrap_or(srcs.len().max(1) as i64);
        let state = match r.get::<_, Option<String>>(17)?.as_deref() {
            None => RecordingState::Finished,
            Some("paused") => RecordingState::Paused,
            Some(_) => RecordingState::Recording,
        };
        let transcript = job_state(r.get::<_, Option<String>>(8)?.as_deref(), r.get(9)?, "transcription");
        let summary = job_state(r.get::<_, Option<String>>(13)?.as_deref(), r.get(14)?, "summary");
        let tags = r
            .get::<_, Option<String>>(15)?
            .filter(|t| serde_json::from_str::<Vec<serde_json::Value>>(t).is_ok())
            .unwrap_or_else(|| "[]".into());
        let created_at: String = r.get(18)?;
        let updated_at: String = r.get::<_, Option<String>>(19)?.unwrap_or_else(|| created_at.clone());
        let new_id = if taken.query_row([old_id], |_| Ok(())).optional()?.is_none() {
            old_id
        } else {
            next_free += 1;
            next_free - 1
        };
        ins.execute(params![
            new_id,
            r.get::<_, Option<String>>(1)?,
            audio.get(r.get(2)?).unwrap_or_default(),
            r.get::<_, Option<i64>>(3)?.unwrap_or(0),
            channels,
            r.get::<_, Option<i64>>(4)?.unwrap_or(16_000),
            enc(&srcs)?,
            r.get::<_, Option<String>>(7)?,
            enc(&state)?,
            enc(&transcript)?,
            r.get::<_, Option<String>>(10)?,
            r.get::<_, Option<String>>(11)?,
            enc(&summary)?,
            r.get::<_, Option<String>>(12)?,
            r.get::<_, Option<String>>(16)?,
            tags,
            created_at,
            updated_at,
        ])?;
        ids.insert(old_id, new_id);
    }

    if columns(v1, "recording_segments")?.is_empty() {
        return Ok((ids.len() as u32, 0));
    }
    let mut stmt = v1.prepare(
        "SELECT recording_id, start_ms, end_ms, text FROM recording_segments ORDER BY recording_id, start_ms, id",
    )?;
    let mut rows = stmt.query([])?;
    let mut segs = 0u32;
    let mut batch: Vec<MeetingSegment> = Vec::new();
    let mut current: Option<i64> = None;
    let flush = |rid: Option<i64>, batch: &mut Vec<MeetingSegment>| -> Result<u32> {
        let n = batch.len() as u32;
        if let Some(new_id) = rid.and_then(|old| ids.get(&old)) {
            meetings::insert_segments(tx, *new_id, batch)?;
        } else if n > 0 {
            log::warn!("v1 import: skipping {n} segments of missing recording {rid:?}");
            batch.clear();
            return Ok(0);
        }
        batch.clear();
        Ok(n)
    };
    while let Some(r) = rows.next()? {
        let rid: i64 = r.get(0)?;
        if current != Some(rid) {
            segs += flush(current, &mut batch)?;
            current = Some(rid);
        }
        batch.push(MeetingSegment {
            start_ms: r.get::<_, i64>(1)?.max(0) as u64,
            end_ms: r.get::<_, i64>(2)?.max(0) as u64,
            speaker: Speaker::Unknown,
            text: r.get::<_, Option<String>>(3)?.unwrap_or_default(),
        });
    }
    segs += flush(current, &mut batch)?;
    Ok((ids.len() as u32, segs))
}

fn parse_bool(v: &str) -> Option<bool> {
    match v.trim().to_ascii_lowercase().as_str() {
        "true" | "1" | "yes" => Some(true),
        "false" | "0" | "no" => Some(false),
        _ => None,
    }
}

fn map_model(v1: &str) -> &'static str {
    match v1 {
        "turbo" | "large-v3-turbo" => "whisper-turbo-q4",
        _ => DEFAULT_MODEL,
    }
}

/// Maps v1's key/value settings (research 01 §3c). Returns the settings and the LLM provider v1 was configured with.
fn map_settings(kv: &HashMap<String, String>) -> (Settings, Option<Provider>) {
    let get = |k: &str| kv.get(k).map(|v| v.trim());
    let flag = |k: &str| get(k).and_then(parse_bool);
    let mut s = Settings::default();

    if let Some(l) = get("language") {
        s.stt.language = if l.is_empty() || l == "auto" { Language::Auto } else { Language::Code(l.into()) };
    }
    if let Some(m) = get("model") {
        s.stt.model = ModelId(map_model(m).into());
    }
    if let Some(d) = get("device") {
        s.stt.compute = match d {
            "cpu" => ComputePref::Cpu,
            "cuda" | "gpu" => ComputePref::Gpu,
            _ => ComputePref::Auto,
        };
    }
    if let Some(days) = get("retention").and_then(|v| v.parse::<i64>().ok()) {
        s.history.retention = match days {
            7 => Retention::Days7,
            30 => Retention::Days30,
            90 => Retention::Days90,
            _ => Retention::Forever,
        };
    }
    if let Some(t) = get("theme") {
        s.ui.theme = match t {
            "light" => Theme::Light,
            "dark" => Theme::Dark,
            _ => Theme::System,
        };
    }
    if let Some(b) = flag("onboarding_complete") {
        s.general.onboarding_done = b;
    }
    if let Some(b) = flag("save_audio_to_history") {
        s.history.keep_audio = b;
    }
    if let Some(b) = flag("show_popup") {
        s.ui.overlay = b;
    }
    if let Some(b) = flag("prepend_space") {
        s.output.prepend_space = b;
    }
    if let Some(b) = flag("recordings_auto_rename_title") {
        s.meetings.auto_title = b;
    }

    s.hotkeys.hold = if flag("hold_hotkey_enabled").unwrap_or(true) {
        get("hold_hotkey").unwrap_or("ctrl+win").parse::<Chord>().ok().or_else(|| Hotkeys::default().hold)
    } else {
        None
    };
    s.hotkeys.toggle = if flag("toggle_hotkey_enabled").unwrap_or(false) {
        get("toggle_hotkey").unwrap_or("ctrl+shift+win").parse::<Chord>().ok()
    } else {
        None
    };

    let mut provider = None;
    if ["llm_preset", "llm_endpoint", "llm_model"].iter().any(|k| kv.contains_key(*k)) {
        let preset = get("llm_preset").filter(|p| !p.is_empty()).unwrap_or("ollama");
        let id = provider_id(preset);
        let (name, default_url) =
            V1_PRESETS.iter().find(|(p, _, _)| *p == id.0).map(|(_, n, u)| (*n, *u)).unwrap_or((preset, ""));
        let model = get("llm_model").unwrap_or(V1_DEFAULT_LLM_MODEL).to_string();
        provider = Some(Provider {
            id: id.clone(),
            kind: ProviderKind::OpenAiCompatible,
            name: name.to_string(),
            base_url: get("llm_endpoint").filter(|u| !u.is_empty()).unwrap_or(default_url).to_string(),
            default_model: (!model.is_empty()).then(|| model.clone()),
        });
        s.meetings.summary_provider = Some(id);
        s.meetings.summary_model = model;
    }
    if let Some(prompt) = kv.get("llm_prompt_template").filter(|p| p.as_str() != V1_DEFAULT_LLM_PROMPT) {
        s.meetings.summary_prompt = Some(prompt.clone());
    }

    (validated(s), provider)
}

fn validated(mut s: Settings) -> Settings {
    let errors = match s.clone().validate() {
        Ok(v) => return v,
        Err(errors) => errors,
    };
    for e in errors {
        log::warn!("v1 import: resetting {} ({})", e.field, e.message);
        match e.field.as_str() {
            "hotkeys.hold" => s.hotkeys.hold = Hotkeys::default().hold,
            "hotkeys.toggle" => s.hotkeys.toggle = None,
            "hotkeys.fix_last" => s.hotkeys.fix_last = None,
            "hotkeys.paste_last" => s.hotkeys.paste_last = None,
            "stt.model" => s.stt.model = ModelId(DEFAULT_MODEL.into()),
            _ => {}
        }
    }
    s.clone().validate().unwrap_or_else(|_| {
        s.hotkeys = Hotkeys::default();
        s.stt.model = ModelId(DEFAULT_MODEL.into());
        s.validate().unwrap_or_default()
    })
}

impl Store {
    /// Imports `~/.VoiceFlow/VoiceFlow.db` once (CONTRACTS §6). Opens it read-only and never writes to it.
    ///
    /// Copies the audio into our folder, then adds the rows in one transaction and records `meta.migrated_from_v1`; a
    /// second call returns an empty report. A failed import leaves nothing behind. The mapped settings are saved only when the store
    /// holds no settings document yet; v1's LLM endpoint becomes a provider row unless one with that id exists.
    pub fn import_v1(&self, v1_db: &Path) -> Result<ImportReport> {
        let v1_db = std::path::absolute(v1_db)?;
        let v1 = open_v1(&v1_db)?;
        let root = v1_db.parent().map(Path::to_path_buf).unwrap_or_default();

        if self.imported_v1()? {
            return Ok(ImportReport::default());
        }
        let ours = self.root.as_ref().context("there is no folder to copy to")?;
        let audio = Copies::make(&v1, &root, ours)?;
        let done = self.import_rows(&v1, &v1_db, &audio);
        if done.is_err() {
            audio.undo(ours);
        }
        done
    }

    /// Has v1's history been copied already?
    pub fn imported_v1(&self) -> Result<bool> {
        Ok(self.meta(MARKER)?.is_some())
    }

    fn import_rows(&self, v1: &Connection, v1_db: &Path, audio: &Copies) -> Result<ImportReport> {
        let mut conn = self.db();
        let tx = conn.transaction()?;
        let kv = read_settings(v1)?;
        let stt_model = format!("v1:{}", kv.get("model").map_or("tiny", |m| m.trim()));
        let mut report = ImportReport { dictations: import_history(v1, &tx, audio, &stt_model)?, ..Default::default() };
        (report.recordings, report.segments) = import_recordings(v1, &tx, audio)?;

        if !kv.is_empty() {
            let (settings, provider) = map_settings(&kv);
            if let Some(p) = provider {
                let exists = tx.query_row("SELECT 1 FROM providers WHERE id = ?1", [&p.id.0], |_| Ok(())).optional()?;
                if exists.is_none() {
                    learning::upsert_provider(&tx, &p)?;
                }
            }
            if tx.query_row("SELECT 1 FROM settings WHERE id = 1", [], |_| Ok(())).optional()?.is_none() {
                save_settings(&tx, &settings)?;
                report.settings = true;
            }
            report.v1_settings = Some(settings);
        }
        report.keyring = V1_PRESETS.iter().map(|(p, _, _)| (p.to_string(), provider_id(p))).collect();

        tx.execute("INSERT INTO meta (key, value) VALUES (?1, ?2)", params![MARKER, path_text(v1_db)])?;
        tx.commit()?;
        log::info!(
            "imported v1: {} dictations, {} recordings, {} segments",
            report.dictations,
            report.recordings,
            report.segments
        );
        Ok(report)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn uri_path_escapes_reserved_characters() {
        assert_eq!(uri_path(Path::new("/home/a b/V?#%.db")), "/home/a%20b/V%3F%23%25.db");
        assert_eq!(uri_path(Path::new("C:\\Users\\x\\VoiceFlow.db")), "/C:/Users/x/VoiceFlow.db");
    }

    #[test]
    fn default_prompt_matches_v1_and_is_not_copied() {
        assert!(
            V1_DEFAULT_LLM_PROMPT.starts_with("You are a meeting-notes assistant. Read the transcript and produce")
        );
        assert!(V1_DEFAULT_LLM_PROMPT.ends_with("Transcript:\n{transcript}\n"));
        let kv: HashMap<String, String> =
            [("llm_prompt_template".to_string(), V1_DEFAULT_LLM_PROMPT.to_string())].into();
        assert_eq!(map_settings(&kv).0.meetings.summary_prompt, None);
    }

    #[test]
    fn settings_map_per_research_table() {
        let kv: HashMap<String, String> = [
            ("language", "de"),
            ("model", "turbo"),
            ("device", "cuda"),
            ("auto_start", "true"),
            ("retention", "30"),
            ("theme", "light"),
            ("onboarding_complete", "true"),
            ("microphone", "3"),
            ("save_audio_to_history", "true"),
            ("show_popup", "false"),
            ("hold_hotkey", "alt+space"),
            ("hold_hotkey_enabled", "true"),
            ("toggle_hotkey", "ctrl+shift+f9"),
            ("toggle_hotkey_enabled", "true"),
            ("prepend_space", "true"),
            ("recordings_auto_transcribe", "false"),
            ("recordings_auto_rename_title", "false"),
            ("llm_preset", "groq"),
            ("llm_endpoint", "https://api.groq.com/openai/v1"),
            ("llm_model", "llama-3.3-70b-versatile"),
            ("llm_prompt_template", "Summarize: {transcript}"),
        ]
        .into_iter()
        .map(|(k, v)| (k.to_string(), v.to_string()))
        .collect();
        let (s, p) = map_settings(&kv);
        assert_eq!(s.stt.language, Language::Code("de".into()));
        assert_eq!(s.stt.model.0, "whisper-turbo-q4");
        assert_eq!(s.stt.compute, ComputePref::Gpu);
        assert!(!s.general.launch_at_login);
        assert_eq!(s.history.retention, Retention::Days30);
        assert_eq!(s.ui.theme, Theme::Light);
        assert!(s.general.onboarding_done);
        assert_eq!(s.audio.input, None);
        assert!(s.history.keep_audio);
        assert!(!s.ui.overlay);
        assert_eq!(s.hotkeys.hold, Some("Alt+Space".parse().unwrap()));
        assert_eq!(s.hotkeys.toggle, Some("Ctrl+Shift+F9".parse().unwrap()));
        assert!(s.output.prepend_space);
        assert!(s.meetings.auto_transcribe, "v1 toggle was broken; v2 default wins");
        assert!(!s.meetings.auto_title);
        assert_eq!(s.meetings.summary_provider, Some(ProviderId("groq".into())));
        assert_eq!(s.meetings.summary_model, "llama-3.3-70b-versatile");
        assert_eq!(s.meetings.summary_prompt.as_deref(), Some("Summarize: {transcript}"));
        let p = p.unwrap();
        assert_eq!((p.id.0.as_str(), p.name.as_str()), ("groq", "Groq"));
        assert_eq!(p.base_url, "https://api.groq.com/openai/v1");
        assert_eq!(p.default_model.as_deref(), Some("llama-3.3-70b-versatile"));
    }

    #[test]
    fn bad_and_duplicate_hotkeys_fall_back() {
        let kv: HashMap<String, String> = [
            ("hold_hotkey", "ctrl+win"),
            ("toggle_hotkey", "win+ctrl"),
            ("toggle_hotkey_enabled", "true"),
            ("model", "distil-large-v3"),
        ]
        .into_iter()
        .map(|(k, v)| (k.to_string(), v.to_string()))
        .collect();
        let (s, p) = map_settings(&kv);
        assert_eq!(s.hotkeys.hold, Hotkeys::default().hold);
        assert_eq!(s.hotkeys.toggle, None, "duplicate of hold");
        assert_eq!(s.stt.model.0, DEFAULT_MODEL);
        assert!(p.is_none());

        let kv: HashMap<String, String> = [("hold_hotkey", "ctrl+nope+win"), ("hold_hotkey_enabled", "true")]
            .into_iter()
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect();
        assert_eq!(map_settings(&kv).0.hotkeys.hold, Hotkeys::default().hold);

        let kv: HashMap<String, String> =
            [("hold_hotkey_enabled", "false")].into_iter().map(|(k, v)| (k.into(), v.into())).collect();
        assert_eq!(map_settings(&kv).0.hotkeys.hold, None);
    }
}
