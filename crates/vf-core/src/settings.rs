use crate::{AppId, Chord, DeviceKey, HotkeyMethod, ModelId, ProviderId};
use serde::{Deserialize, Serialize};
use serde_json::Value;

/// Catalog ids `validate` accepts. Imported model files use the `custom:` prefix.
pub const KNOWN_MODELS: &[&str] = &[
    "cohere-2-nano-q8",
    "cohere-2-nano-q4",
    "parakeet-v3-q8",
    "parakeet-110m-q8",
    "cohere-2-q4",
    "whisper-turbo-q4",
    "parakeet-unified-en-q8",
    "qwen3-asr-0.6b-q8",
    "qwen3-asr-1.7b-q4",
    "gigaam-v4-q8",
];
/// 2: recent audio is kept and an idle speech model is unloaded.
pub const SETTINGS_VERSION: u32 = 2;
pub const DEFAULT_MODEL: &str = "cohere-2-nano-q8";
pub const CUSTOM_MODEL_PREFIX: &str = "custom:";

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, specta::Type)]
#[serde(default)]
pub struct Settings {
    pub version: u32,
    pub general: General,
    pub hotkeys: Hotkeys,
    pub audio: Audio,
    pub stt: Stt,
    pub text: Text,
    pub output: Output,
    pub ui: Ui,
    pub history: History,
    pub meetings: Meetings,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, specta::Type)]
#[serde(default)]
pub struct General {
    pub onboarding_done: bool,
    pub launch_at_login: bool,
    pub learning: bool,
    /// VoiceFlow uses no network at all. Everything that needs it says so.
    pub offline: bool,
    /// Looks for a new version once a day and installs it on quit. Off: only when the user asks.
    pub updates: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, specta::Type)]
#[serde(default)]
pub struct Hotkeys {
    pub hold: Option<Chord>,
    pub toggle: Option<Chord>,
    pub fix_last: Option<Chord>,
    pub paste_last: Option<Chord>,
    /// Second hold key that dictates in `stt.alt_language`.
    pub language_hold: Option<Chord>,
    pub method: MethodPref<HotkeyMethod>,
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize, specta::Type)]
pub enum MethodPref<T> {
    #[default]
    Auto,
    Force(T),
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, specta::Type)]
#[serde(default)]
pub struct Audio {
    pub input: Option<DeviceKey>,
    pub cues: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, specta::Type)]
#[serde(default)]
pub struct Stt {
    pub model: ModelId,
    pub language: Language,
    pub compute: ComputePref,
    /// Language forced while the `hotkeys.language_hold` key is held.
    pub alt_language: Language,
    pub unload_after: UnloadAfter,
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize, specta::Type)]
pub enum Language {
    #[default]
    Auto,
    Code(String),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, specta::Type)]
pub enum ComputePref {
    #[default]
    Auto,
    Cpu,
    Gpu,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, specta::Type)]
#[serde(default)]
pub struct Text {
    pub fillers: bool,
    pub spoken_punctuation: bool,
    pub scratch_that: bool,
    /// Writes file names the way the project spells them.
    pub file_names: bool,
    pub cleanup: Cleanup,
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize, specta::Type)]
#[serde(default)]
pub struct Cleanup {
    pub enabled: bool,
    pub provider: Option<ProviderId>,
    pub model: String,
    pub style: Style,
    /// The user's own words added to the built-in prompt. May use `${output}`, `${app}` and `${vocabulary}`.
    pub instruction: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, specta::Type)]
pub enum Style {
    #[default]
    Natural,
    Formal,
    Casual,
    Code,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, specta::Type)]
#[serde(default)]
pub struct Output {
    pub mode: OutputMode,
    pub chord: PasteChord,
    pub restore_clipboard: bool,
    pub prepend_space: bool,
    /// Adds one trailing space so back-to-back dictations flow.
    pub append_space: bool,
    pub per_app: Vec<AppOverride>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, specta::Type)]
pub enum OutputMode {
    /// Documents written before Type mode was removed say `Type`.
    #[default]
    #[serde(alias = "Type")]
    Paste,
    ClipboardOnly,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, specta::Type)]
pub enum PasteChord {
    #[default]
    Auto,
    CtrlV,
    CtrlShiftV,
    ShiftInsert,
    CmdV,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, specta::Type)]
pub struct AppOverride {
    pub app: AppId,
    pub chord: Option<PasteChord>,
    pub cleanup: Option<bool>,
    pub style: Option<Style>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, specta::Type)]
#[serde(default)]
pub struct Ui {
    pub theme: Theme,
    pub overlay: bool,
    pub overlay_position: OverlayPosition,
    /// The pill shows the last words while the user talks.
    pub live_words: bool,
    pub reduced_motion: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, specta::Type)]
pub enum Theme {
    #[default]
    System,
    Dark,
    Light,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, specta::Type)]
pub enum OverlayPosition {
    #[default]
    Bottom,
    Top,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, specta::Type)]
#[serde(default)]
pub struct History {
    pub retention: Retention,
    /// Keep a delivered dictation's audio for a day. One that was not delivered always keeps it that long.
    pub keep_audio: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, specta::Type)]
pub enum Retention {
    Days7,
    Days30,
    Days90,
    #[default]
    Forever,
}

impl Retention {
    pub fn days(self) -> Option<u32> {
        match self {
            Retention::Days7 => Some(7),
            Retention::Days30 => Some(30),
            Retention::Days90 => Some(90),
            Retention::Forever => None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, specta::Type)]
#[serde(default)]
pub struct Meetings {
    pub mic: Option<DeviceKey>,
    pub loopback: Option<DeviceKey>,
    pub auto_transcribe: bool,
    pub auto_summarize: bool,
    pub auto_title: bool,
    pub summary_provider: Option<ProviderId>,
    pub summary_model: String,
    pub summary_prompt: Option<String>,
}

/// How long the dictation STT worker may sit idle before it exits to return its memory.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, specta::Type)]
pub enum UnloadAfter {
    Never,
    Min5,
    #[default]
    Min15,
    Hour1,
}

impl UnloadAfter {
    pub fn duration(self) -> Option<std::time::Duration> {
        let mins = match self {
            UnloadAfter::Never => return None,
            UnloadAfter::Min5 => 5,
            UnloadAfter::Min15 => 15,
            UnloadAfter::Hour1 => 60,
        };
        Some(std::time::Duration::from_secs(mins * 60))
    }
}

pub const MAX_INSTRUCTION_CHARS: usize = 8_000;

impl Default for Settings {
    fn default() -> Self {
        Settings {
            version: SETTINGS_VERSION,
            general: General::default(),
            hotkeys: Hotkeys::default(),
            audio: Audio::default(),
            stt: Stt::default(),
            text: Text::default(),
            output: Output::default(),
            ui: Ui::default(),
            history: History::default(),
            meetings: Meetings::default(),
        }
    }
}

impl Default for General {
    fn default() -> Self {
        General { onboarding_done: false, launch_at_login: false, learning: true, offline: false, updates: true }
    }
}

impl Default for Hotkeys {
    fn default() -> Self {
        Hotkeys {
            hold: Some(Chord(vec![crate::Key::Ctrl, crate::Key::Super])),
            toggle: None,
            fix_last: None,
            paste_last: None,
            language_hold: None,
            method: MethodPref::Auto,
        }
    }
}

impl Default for Audio {
    fn default() -> Self {
        Audio { input: None, cues: true }
    }
}

impl Default for Stt {
    fn default() -> Self {
        Stt {
            model: ModelId(DEFAULT_MODEL.into()),
            language: Language::Auto,
            compute: ComputePref::Auto,
            alt_language: Language::Code("en".into()),
            unload_after: UnloadAfter::default(),
        }
    }
}

impl Default for Text {
    fn default() -> Self {
        Text {
            fillers: true,
            spoken_punctuation: false,
            scratch_that: false,
            file_names: true,
            cleanup: Cleanup::default(),
        }
    }
}

impl Default for Output {
    fn default() -> Self {
        Output {
            mode: OutputMode::Paste,
            chord: PasteChord::Auto,
            restore_clipboard: true,
            prepend_space: false,
            append_space: false,
            per_app: Vec::new(),
        }
    }
}

impl Default for Ui {
    fn default() -> Self {
        Ui {
            theme: Theme::System,
            overlay: true,
            overlay_position: OverlayPosition::Bottom,
            live_words: true,
            reduced_motion: false,
        }
    }
}

impl Default for History {
    fn default() -> Self {
        History { retention: Retention::default(), keep_audio: true }
    }
}

impl Default for Meetings {
    fn default() -> Self {
        Meetings {
            mic: None,
            loopback: None,
            auto_transcribe: true,
            auto_summarize: false,
            auto_title: true,
            summary_provider: None,
            summary_model: String::new(),
            summary_prompt: None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, specta::Type)]
pub struct FieldError {
    pub field: String,
    pub message: String,
}

impl Settings {
    /// Reads a stored document, including ones older versions wrote.
    pub fn from_json(json: &str) -> serde_json::Result<Settings> {
        let mut doc: Value = serde_json::from_str(json)?;
        carry_selected_prompt(&mut doc);
        take_new_defaults(&mut doc);
        serde_json::from_value(doc)
    }

    /// Reads a stored document, whatever is in it. A value that is damaged or unknown gets its default, and its path
    /// (`ui.theme`) is in the second part; the others stay. An empty path is the whole document.
    pub fn read(json: &str) -> (Settings, Vec<String>) {
        let mut lost = Vec::new();
        let Ok(mut doc @ Value::Object(_)) = serde_json::from_str::<Value>(json) else {
            return (Settings::default(), vec![String::new()]);
        };
        let mut s = Settings::from_json(json).unwrap_or_else(|_| {
            carry_selected_prompt(&mut doc);
            take_new_defaults(&mut doc);
            let mut good = default_doc();
            settle(&mut good, "", &doc, &mut lost);
            serde_json::from_value(good).unwrap_or_default()
        });
        // Each round resets at least one field, and there are not many it can complain about.
        for _ in 0..8 {
            let errors = match s.clone().validate() {
                Ok(s) => return (s, lost),
                Err(errors) => errors,
            };
            let mut doc = serde_json::to_value(&s).unwrap_or_default();
            for e in errors {
                let at = pointer(&e.field);
                // A key that is taken goes away; the first one keeps it.
                let taken = lost.contains(&e.field) || e.message.contains("already bound");
                let usual = if taken { Value::Null } else { default_doc().pointer(&at).cloned().unwrap_or_default() };
                if let Some(slot) = doc.pointer_mut(&at) {
                    *slot = usual;
                }
                if !lost.contains(&e.field) {
                    lost.push(e.field);
                }
            }
            s = serde_json::from_value(doc).unwrap_or_default();
        }
        (Settings::default(), vec![String::new()])
    }

    /// Normalizes chords and rejects duplicate chords across bindings (R13) and unknown model ids.
    pub fn validate(mut self) -> Result<Settings, Vec<FieldError>> {
        let mut errors = Vec::new();
        let mut seen: Vec<(&'static str, Chord)> = Vec::new();
        let h = &mut self.hotkeys;
        for (field, slot) in [
            ("hotkeys.hold", &mut h.hold),
            ("hotkeys.toggle", &mut h.toggle),
            ("hotkeys.fix_last", &mut h.fix_last),
            ("hotkeys.paste_last", &mut h.paste_last),
            ("hotkeys.language_hold", &mut h.language_hold),
        ] {
            let Some(chord) = slot.take() else { continue };
            match chord.normalize() {
                Ok(chord) => {
                    if let Some((other, _)) = seen.iter().find(|(_, c)| *c == chord) {
                        errors.push(FieldError {
                            field: field.into(),
                            message: format!("{chord} is already bound to {other}"),
                        });
                    }
                    seen.push((field, chord.clone()));
                    *slot = Some(chord);
                }
                Err(e) => errors.push(FieldError { field: field.into(), message: e.to_string() }),
            }
        }
        let model = self.stt.model.0.as_str();
        if !KNOWN_MODELS.contains(&model) && !model.starts_with(CUSTOM_MODEL_PREFIX) {
            errors.push(FieldError { field: "stt.model".into(), message: format!("unknown model '{model}'") });
        }
        if self.text.cleanup.instruction.chars().count() > MAX_INSTRUCTION_CHARS {
            errors.push(FieldError {
                field: "text.cleanup.instruction".into(),
                message: format!("longer than {MAX_INSTRUCTION_CHARS} characters"),
            });
        }
        if errors.is_empty() { Ok(self) } else { Err(errors) }
    }
}

fn default_doc() -> Value {
    serde_json::to_value(Settings::default()).unwrap_or_default()
}

fn pointer(path: &str) -> String {
    if path.is_empty() { String::new() } else { format!("/{}", path.replace('.', "/")) }
}

/// Puts `value` into the good document `doc` at `path`: whole if it can be read there, else part by part.
fn settle(doc: &mut Value, path: &str, value: &Value, lost: &mut Vec<String>) {
    let at = pointer(path);
    let Some(usual) = doc.pointer(&at).cloned() else { return };
    let mut fits = |v: Value| {
        if let Some(slot) = doc.pointer_mut(&at) {
            *slot = v;
        }
        let ok = Settings::deserialize(&*doc).is_ok();
        if !ok && let Some(slot) = doc.pointer_mut(&at) {
            *slot = usual.clone();
        }
        ok
    };
    if fits(value.clone()) {
        return;
    }
    let before = lost.len();
    match (&usual, value) {
        (Value::Object(known), Value::Object(found)) => {
            for (key, v) in found.iter().filter(|(k, _)| known.contains_key(*k)) {
                let path = if path.is_empty() { key.clone() } else { format!("{path}.{key}") };
                settle(doc, &path, v, lost);
            }
        }
        (Value::Array(_), Value::Array(items)) if items.iter().any(Value::is_object) => {
            // An item keeps the parts that can be read; one that can't do without the others is left out.
            let mut good = Vec::new();
            for item in items {
                let keys: Vec<&String> = item.as_object().into_iter().flat_map(|o| o.keys()).take(8).collect();
                let mut without: Vec<u32> = (0..1 << keys.len()).collect();
                without.sort_by_key(|m| m.count_ones());
                good.extend(without.into_iter().find_map(|mask| {
                    let mut item = item.clone();
                    for (_, key) in keys.iter().enumerate().filter(|(i, _)| mask & (1 << i) != 0) {
                        item[key.as_str()] = Value::Null;
                    }
                    fits(vec![item.clone()].into()).then_some(item)
                }));
            }
            fits(good.into());
            lost.push(path.into());
        }
        _ => {}
    }
    if lost.len() == before {
        lost.push(path.into());
    }
}

/// Version 1 stored every field, so its old defaults look like choices. Audio off and never unloading were defaults.
fn take_new_defaults(doc: &mut Value) {
    if !doc.is_object() || doc.get("version").and_then(|v| v.as_u64()).unwrap_or(1) >= u64::from(SETTINGS_VERSION) {
        return;
    }
    if let Some(history) = doc.get_mut("history").and_then(|h| h.as_object_mut()) {
        history.remove("keep_audio");
    }
    if let Some(stt) = doc.get_mut("stt").and_then(|s| s.as_object_mut())
        && stt.get("unload_after").is_some_and(|u| u == "Never")
    {
        stt.remove("unload_after");
    }
    doc["version"] = SETTINGS_VERSION.into();
}

/// The prompt library became one instruction: the prompt that was selected.
fn carry_selected_prompt(doc: &mut Value) {
    let Some(cleanup) = doc.pointer_mut("/text/cleanup").and_then(|c| c.as_object_mut()) else { return };
    if cleanup.contains_key("instruction") {
        return;
    }
    let selected = cleanup.get("prompt").filter(|id| id.is_string()).and_then(|id| {
        cleanup.get("prompts")?.as_array()?.iter().find(|p| p.get("id") == Some(id))?.get("template").cloned()
    });
    if let Some(template) = selected {
        cleanup.insert("instruction".into(), template);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Key, NamedKey};

    fn every_field_changed() -> Settings {
        Settings {
            version: 7,
            general: General {
                onboarding_done: true,
                launch_at_login: true,
                learning: false,
                offline: true,
                updates: false,
            },
            hotkeys: Hotkeys {
                hold: Some("Alt+Space".parse().unwrap()),
                toggle: Some("Ctrl+Shift+F9".parse().unwrap()),
                fix_last: Some("Super+F".parse().unwrap()),
                paste_last: Some("Super+V".parse().unwrap()),
                language_hold: Some("Ctrl+Alt".parse().unwrap()),
                method: MethodPref::Force(HotkeyMethod::Portal),
            },
            audio: Audio { input: Some(DeviceKey("usb-mic".into())), cues: false },
            stt: Stt {
                model: ModelId("parakeet-v3-q8".into()),
                language: Language::Code("de".into()),
                compute: ComputePref::Gpu,
                alt_language: Language::Code("fr".into()),
                unload_after: UnloadAfter::Hour1,
            },
            text: Text {
                fillers: false,
                spoken_punctuation: true,
                scratch_that: true,
                file_names: false,
                cleanup: Cleanup {
                    enabled: true,
                    provider: Some(ProviderId("groq".into())),
                    model: "llama".into(),
                    style: Style::Code,
                    instruction: "Rewrite as an email".into(),
                },
            },
            output: Output {
                mode: OutputMode::ClipboardOnly,
                chord: PasteChord::CtrlShiftV,
                restore_clipboard: false,
                prepend_space: true,
                append_space: true,
                per_app: vec![AppOverride {
                    app: AppId("foot".into()),
                    chord: Some(PasteChord::ShiftInsert),
                    cleanup: Some(false),
                    style: Some(Style::Casual),
                }],
            },
            ui: Ui {
                theme: Theme::Dark,
                overlay: false,
                overlay_position: OverlayPosition::Top,
                live_words: false,
                reduced_motion: true,
            },
            history: History { retention: Retention::Days30, keep_audio: false },
            meetings: Meetings {
                mic: Some(DeviceKey("mic".into())),
                loopback: Some(DeviceKey("monitor".into())),
                auto_transcribe: false,
                auto_summarize: true,
                auto_title: false,
                summary_provider: Some(ProviderId("anthropic".into())),
                summary_model: "claude-sonnet-5-5".into(),
                summary_prompt: Some("Bullet points".into()),
            },
        }
    }

    /// `every_field_changed` as a stored document that `validate` accepts.
    fn doc() -> (Settings, Value) {
        let s = every_field_changed();
        (s.clone(), serde_json::to_value(s).unwrap())
    }

    #[test]
    fn a_bad_value_costs_only_itself() {
        let (all, good) = doc();
        assert_eq!(Settings::read(&good.to_string()), (all.clone(), vec![]));
        let d = Settings::default();
        type Case = (&'static str, Value, fn(&mut Settings, &Settings));
        let cases: [Case; 10] = [
            ("ui.theme", "Neon".into(), |s, d| s.ui.theme = d.ui.theme),
            ("ui.reduced_motion", "yes".into(), |s, d| s.ui.reduced_motion = d.ui.reduced_motion),
            ("stt.language", 7.into(), |s, d| s.stt.language = d.stt.language.clone()),
            ("stt.alt_language", serde_json::json!({"Tongue": "de"}), |s, d| {
                s.stt.alt_language = d.stt.alt_language.clone()
            }),
            ("stt.model", "gone-model".into(), |s, d| s.stt.model = d.stt.model.clone()),
            ("hotkeys.hold", vec!["Hyper"].into(), |s, d| s.hotkeys.hold = d.hotkeys.hold.clone()),
            ("hotkeys.method", serde_json::json!({"Force": "Telepathy"}), |s, d| {
                s.hotkeys.method = d.hotkeys.method.clone()
            }),
            ("history.retention", Value::Null, |s, d| s.history.retention = d.history.retention),
            ("meetings", "none".into(), |s, d| s.meetings = d.meetings.clone()),
            ("text.cleanup.enabled", serde_json::json!([1]), |s, d| s.text.cleanup.enabled = d.text.cleanup.enabled),
        ];
        let (mut both, mut both_want) = (good.clone(), all.clone());
        for (path, bad, reset) in &cases {
            let mut doc = good.clone();
            *doc.pointer_mut(&pointer(path)).unwrap() = bad.clone();
            *both.pointer_mut(&pointer(path)).unwrap() = bad.clone();
            let mut want = all.clone();
            reset(&mut want, &d);
            reset(&mut both_want, &d);
            assert_eq!(Settings::read(&doc.to_string()), (want, vec![path.to_string()]), "{path}");
        }
        let (got, lost) = Settings::read(&both.to_string());
        assert_eq!(got, both_want);
        assert_eq!(lost.len(), cases.len(), "{lost:?}");
    }

    #[test]
    fn settings_a_newer_version_added_are_no_reason_to_lose_the_others() {
        let (all, mut doc) = doc();
        doc["future"] = serde_json::json!({ "a": 1 });
        doc["ui"]["sparkle"] = 9.into();
        assert_eq!(Settings::read(&doc.to_string()), (all, vec![]));
    }

    #[test]
    fn an_app_keeps_the_parts_that_can_be_read() {
        let (all, mut doc) = doc();
        let mine = doc["output"]["per_app"][0].clone();
        let mut odd = mine.clone();
        (odd["chord"], odd["style"]) = ("CtrlY".into(), 4.into());
        doc["output"]["per_app"] = vec![odd, serde_json::json!({ "app": 5 }), mine].into();
        let (got, lost) = Settings::read(&doc.to_string());
        let whole = all.output.per_app[0].clone();
        assert_eq!(got.output.per_app, [AppOverride { chord: None, style: None, ..whole.clone() }, whole]);
        assert_eq!((got.output.mode, lost), (all.output.mode, vec!["output.per_app".to_string()]));
    }

    #[test]
    fn a_key_used_twice_stays_with_the_first() {
        let (_, mut doc) = doc();
        doc["hotkeys"]["toggle"] = doc["hotkeys"]["hold"].clone();
        let (got, lost) = Settings::read(&doc.to_string());
        assert_eq!((got.hotkeys.toggle, lost), (None, vec!["hotkeys.toggle".to_string()]));
        assert_eq!(got.hotkeys.hold, every_field_changed().hotkeys.hold);
    }

    #[test]
    fn a_document_that_is_no_document_gives_the_defaults() {
        for json in ["", "{ not json", "null", "[1]"] {
            assert_eq!(Settings::read(json), (Settings::default(), vec![String::new()]), "{json}");
        }
        // Too old to have a version, and damaged too.
        let (s, lost) = Settings::read(r#"{"history": {"keep_audio": false}, "ui": {"theme": 1, "overlay": false}}"#);
        assert!(s.history.keep_audio && !s.ui.overlay);
        assert_eq!(lost, ["ui.theme"]);
    }

    #[test]
    fn json_round_trips_every_field() {
        let s = every_field_changed();
        let back: Settings = serde_json::from_str(&serde_json::to_string(&s).unwrap()).unwrap();
        assert_eq!(back, s);
        let d = Settings::default();
        assert_ne!(s.general, d.general);
        assert_ne!(s.hotkeys, d.hotkeys);
        assert_ne!(s.audio, d.audio);
        assert_ne!(s.stt, d.stt);
        assert_ne!(s.text, d.text);
        assert_ne!(s.output, d.output);
        assert_ne!(s.ui, d.ui);
        assert_ne!(s.history, d.history);
        assert_ne!(s.meetings, d.meetings);
    }

    /// Every leaf of `every_field_changed()` differs from the default, so a new field left at its default value
    /// there (which the struct literal alone would accept) fails here and its round trip is really tested.
    #[test]
    fn every_field_changed_changes_every_leaf() {
        fn same_leaves(a: &Value, b: &Value, path: String, out: &mut Vec<String>) {
            match (a, b) {
                (Value::Object(a), Value::Object(b)) => {
                    for (k, v) in a {
                        same_leaves(v, b.get(k).unwrap_or(&Value::Null), format!("{path}.{k}"), out);
                    }
                }
                _ if a == b => out.push(path),
                _ => {}
            }
        }
        let mut same = Vec::new();
        let d = serde_json::to_value(Settings::default()).unwrap();
        let s = serde_json::to_value(every_field_changed()).unwrap();
        same_leaves(&d, &s, String::new(), &mut same);
        assert!(same.is_empty(), "every_field_changed() leaves these at their default: {same:?}");
    }

    #[test]
    fn old_documents_load_and_unknown_fields_are_ignored() {
        let s: Settings = serde_json::from_str(r#"{"ui":{"theme":"Dark"},"future":1}"#).unwrap();
        assert_eq!(s.ui.theme, Theme::Dark);
        assert!(s.ui.overlay);
        assert_eq!(s.stt.model.0, DEFAULT_MODEL);
    }

    #[test]
    fn spoken_commands_are_off_unless_the_stored_document_turns_them_on() {
        let text = |json: &str| {
            let t = Settings::from_json(json).unwrap().text;
            (t.fillers, t.spoken_punctuation, t.scratch_that)
        };
        assert_eq!(text("{}"), (true, false, false));
        assert_eq!(
            text(r#"{"text":{"fillers":false,"spoken_punctuation":true,"scratch_that":true}}"#),
            (false, true, true)
        );
    }

    #[test]
    fn default_validates() {
        assert_eq!(Settings::default().validate().unwrap(), Settings::default());
    }

    #[test]
    fn duplicate_chords_are_rejected() {
        let mut s = Settings::default();
        s.hotkeys.toggle = Some(Chord(vec![Key::Super, Key::Ctrl]));
        let errs = s.validate().unwrap_err();
        assert_eq!(errs.len(), 1);
        assert_eq!(errs[0].field, "hotkeys.toggle");
    }

    #[test]
    fn duplicate_language_hold_rejected() {
        let mut s = Settings::default();
        s.hotkeys.language_hold = Some(Chord(vec![Key::Super, Key::Ctrl]));
        let errs = s.validate().unwrap_err();
        assert_eq!(errs.len(), 1);
        assert_eq!(errs[0].field, "hotkeys.language_hold");
    }

    #[test]
    fn validate_normalizes_chords() {
        let mut s = Settings::default();
        s.hotkeys.hold = Some(Chord(vec![Key::Named(NamedKey::Space), Key::Alt]));
        let s = s.validate().unwrap();
        assert_eq!(s.hotkeys.hold.unwrap().0, vec![Key::Alt, Key::Named(NamedKey::Space)]);
    }

    #[test]
    fn unknown_model_is_rejected_and_custom_is_allowed() {
        let mut s = Settings::default();
        s.stt.model = ModelId("nope".into());
        assert_eq!(s.clone().validate().unwrap_err()[0].field, "stt.model");
        s.stt.model = ModelId("custom:my-model".into());
        assert!(s.validate().is_ok());
    }

    #[test]
    fn unload_after_durations() {
        assert_eq!(Settings::default().stt.unload_after, UnloadAfter::Min15);
        assert_eq!(UnloadAfter::Never.duration(), None);
        assert_eq!(UnloadAfter::Min5.duration(), Some(std::time::Duration::from_secs(300)));
        assert_eq!(UnloadAfter::Min15.duration(), Some(std::time::Duration::from_secs(900)));
        assert_eq!(UnloadAfter::Hour1.duration(), Some(std::time::Duration::from_secs(3600)));
    }

    #[test]
    fn a_version_1_document_takes_the_new_defaults_once() {
        let v1 = |unload: &str| {
            format!(
                r#"{{"version":1,"stt":{{"unload_after":"{unload}"}},"history":{{"retention":"Days30","keep_audio":false}}}}"#
            )
        };
        let s = Settings::from_json(&v1("Never")).unwrap();
        assert_eq!((s.version, s.stt.unload_after), (SETTINGS_VERSION, UnloadAfter::Min15));
        assert_eq!(s.history, History { retention: Retention::Days30, keep_audio: true });
        assert_eq!(Settings::from_json(&v1("Min5")).unwrap().stt.unload_after, UnloadAfter::Min5);

        let mut off = s;
        off.history.keep_audio = false;
        off.stt.unload_after = UnloadAfter::Never;
        assert_eq!(Settings::from_json(&serde_json::to_string(&off).unwrap()).unwrap(), off);
    }

    #[test]
    fn the_instruction_is_bounded() {
        let mut s = Settings::default();
        s.text.cleanup.instruction = "x".repeat(MAX_INSTRUCTION_CHARS);
        assert!(s.clone().validate().is_ok());
        s.text.cleanup.instruction.push('x');
        assert_eq!(s.validate().unwrap_err()[0].field, "text.cleanup.instruction");
    }

    /// Every removed setting at a non-default value, as the build before the removals wrote it.
    #[test]
    fn a_document_with_the_removed_settings_loads() {
        let old = r#"{"version":1,
            "hotkeys":{"command":["Super","E"],"method":{"Force":"XxHotkey"}},
            "audio":{"cues":false,"pause_media":true},
            "stt":{"incremental":false,"unload_after":"Min15"},
            "text":{"cleanup":{"enabled":true,"style":"Formal","prompt":"b",
                "prompts":[{"id":"a","name":"A","template":"one"},{"id":"b","name":"B","template":"two"}]}},
            "output":{"mode":"Type","append_space":true,
                "per_app":[{"app":"foot","chord":null,"cleanup":true,"style":null,"prompt":"a"}]}}"#;
        let s = Settings::from_json(old).unwrap();
        assert_eq!(s.output.mode, OutputMode::Paste);
        assert_eq!(s.text.cleanup.instruction, "two");
        assert_eq!(s.text.cleanup.style, Style::Formal);
        assert_eq!(s.stt.unload_after, UnloadAfter::Min15);
        assert_eq!(s.output.per_app[0].cleanup, Some(true));
        assert!(!s.audio.cues && s.output.append_space);
        assert!(s.validate().is_ok());
    }

    /// A file written by the version with 48 controls, each one moved, most of them hidden now.
    #[test]
    fn an_old_file_with_every_field_changed_keeps_the_users_choices() {
        let mut old = serde_json::to_value(every_field_changed()).unwrap();
        old["version"] = 1.into();
        old["hotkeys"]["command"] = serde_json::json!(["Super", "E"]);
        old["audio"]["pause_media"] = true.into();
        old["stt"]["incremental"] = false.into();
        let s = Settings::from_json(&old.to_string()).unwrap().validate().unwrap();

        let mut want = every_field_changed().validate().unwrap();
        want.version = SETTINGS_VERSION;
        want.history.keep_audio = true; // The one new default a version 1 file takes.
        assert_eq!(s, want);
        assert!(s.hotkeys.hold.is_some() && s.hotkeys.toggle.is_some(), "both old talk keys still work");
    }

    /// The Settings page accounts for every field: shown, automatic or removed. A field added here and forgotten there
    /// fails, and so does a hidden field whose "let VoiceFlow decide" value is not the default.
    #[test]
    fn the_settings_page_accounts_for_every_field() {
        fn leaves(v: &Value, path: &str, out: &mut Vec<(String, Value)>) {
            match v {
                // `{"Code": "en"}` is one value: a variant, not a group of fields.
                Value::Object(fields) if !fields.keys().any(|k| k.starts_with(char::is_uppercase)) => {
                    for (k, v) in fields {
                        leaves(v, &if path.is_empty() { k.clone() } else { format!("{path}.{k}") }, out);
                    }
                }
                _ => out.push((path.to_owned(), v.clone())),
            }
        }
        let table = include_str!("../../../app/src/dashboard/routes/settingsFields.ts");
        let mut fields = Vec::new();
        leaves(&serde_json::to_value(Settings::default()).unwrap(), "", &mut fields);
        for (path, default) in fields.iter().filter(|(path, _)| path != "version") {
            let mut lines = table.lines().filter(|l| l.contains(&format!("{{ path: \"{path}\",")));
            let line = lines.next().unwrap_or_else(|| panic!("{path} is not in settingsFields.ts"));
            assert!(lines.next().is_none(), "{path} is in settingsFields.ts twice");
            assert!(!line.contains("as: \"removed\""), "{path} still exists");
            if let Some((_, auto)) = line.split_once("auto: ") {
                let auto = auto.trim_end_matches([' ', '}', ',']);
                assert_eq!(auto, default.to_string(), "{path}: the page resets it to something else than the default");
            }
        }
    }
}
