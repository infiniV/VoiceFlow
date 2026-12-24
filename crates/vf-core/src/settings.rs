use crate::{AppId, Chord, DeviceKey, HotkeyMethod, ModelId, ProviderId};
use serde::{Deserialize, Serialize};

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
    /// Command mode: hold, speak an instruction, and the selection is rewritten (F9).
    pub command: Option<Chord>,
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
    pub pause_media: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, specta::Type)]
#[serde(default)]
pub struct Stt {
    pub model: ModelId,
    pub language: Language,
    pub compute: ComputePref,
    pub incremental: bool,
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
    pub cleanup: Cleanup,
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize, specta::Type)]
#[serde(default)]
pub struct Cleanup {
    pub enabled: bool,
    pub provider: Option<ProviderId>,
    pub model: String,
    pub style: Style,
    pub prompts: Vec<CleanupPrompt>,
    /// Selected prompt id; `None` uses the built-in prompt with `style`.
    pub prompt: Option<String>,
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
    #[default]
    Paste,
    Type,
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
    /// Prompt id for this app; `None` uses `Cleanup.prompt`.
    #[serde(default)]
    pub prompt: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, specta::Type)]
#[serde(default)]
pub struct Ui {
    pub theme: Theme,
    pub overlay: bool,
    pub overlay_position: OverlayPosition,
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

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize, specta::Type)]
#[serde(default)]
pub struct History {
    pub retention: Retention,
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
    #[default]
    Never,
    Min5,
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

/// A named cleanup prompt. `template` may use `${output}`, `${app}` and `${vocabulary}`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, specta::Type)]
pub struct CleanupPrompt {
    pub id: String,
    pub name: String,
    pub template: String,
}

pub const MAX_PROMPT_CHARS: usize = 8_000;

impl Default for Settings {
    fn default() -> Self {
        Settings {
            version: 1,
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
        General { onboarding_done: false, launch_at_login: false, learning: true }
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
            command: None,
            method: MethodPref::Auto,
        }
    }
}

impl Default for Audio {
    fn default() -> Self {
        Audio { input: None, cues: true, pause_media: false }
    }
}

impl Default for Stt {
    fn default() -> Self {
        Stt {
            model: ModelId(DEFAULT_MODEL.into()),
            language: Language::Auto,
            compute: ComputePref::Auto,
            incremental: true,
            alt_language: Language::Code("en".into()),
            unload_after: UnloadAfter::Never,
        }
    }
}

impl Default for Text {
    fn default() -> Self {
        Text { fillers: true, spoken_punctuation: true, scratch_that: true, cleanup: Cleanup::default() }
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
        Ui { theme: Theme::System, overlay: true, overlay_position: OverlayPosition::Bottom, reduced_motion: false }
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
            ("hotkeys.command", &mut h.command),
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
        validate_prompts(&self, &mut errors);
        if errors.is_empty() { Ok(self) } else { Err(errors) }
    }
}

fn validate_prompts(s: &Settings, errors: &mut Vec<FieldError>) {
    let c = &s.text.cleanup;
    let mut err = |field: &str, message: String| errors.push(FieldError { field: field.into(), message });
    for (i, p) in c.prompts.iter().enumerate() {
        if p.id.trim().is_empty() {
            err("text.cleanup.prompts", format!("prompt '{}' has no id", p.name));
        } else if c.prompts[..i].iter().any(|q| q.id == p.id) {
            err("text.cleanup.prompts", format!("duplicate prompt id '{}'", p.id));
        }
        if p.template.trim().is_empty() {
            err("text.cleanup.prompts", format!("prompt '{}' is empty", p.name));
        } else if p.template.chars().count() > MAX_PROMPT_CHARS {
            err("text.cleanup.prompts", format!("prompt '{}' is longer than {MAX_PROMPT_CHARS} characters", p.name));
        }
    }
    let exists = |id: &str| c.prompts.iter().any(|p| p.id == id);
    if let Some(id) = &c.prompt
        && !exists(id)
    {
        err("text.cleanup.prompt", format!("unknown prompt '{id}'"));
    }
    for o in &s.output.per_app {
        if let Some(id) = &o.prompt
            && !exists(id)
        {
            err("output.per_app", format!("unknown prompt '{id}' for {}", o.app.0));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Key, NamedKey};

    fn every_field_changed() -> Settings {
        Settings {
            version: 7,
            general: General { onboarding_done: true, launch_at_login: true, learning: false },
            hotkeys: Hotkeys {
                hold: Some("Alt+Space".parse().unwrap()),
                toggle: Some("Ctrl+Shift+F9".parse().unwrap()),
                fix_last: Some("Super+F".parse().unwrap()),
                paste_last: Some("Super+V".parse().unwrap()),
                language_hold: Some("Ctrl+Alt".parse().unwrap()),
                command: Some("Super+E".parse().unwrap()),
                method: MethodPref::Force(HotkeyMethod::Portal),
            },
            audio: Audio { input: Some(DeviceKey("usb-mic".into())), cues: false, pause_media: true },
            stt: Stt {
                model: ModelId("parakeet-v3-q8".into()),
                language: Language::Code("de".into()),
                compute: ComputePref::Gpu,
                incremental: false,
                alt_language: Language::Code("fr".into()),
                unload_after: UnloadAfter::Min15,
            },
            text: Text {
                fillers: false,
                spoken_punctuation: false,
                scratch_that: false,
                cleanup: Cleanup {
                    enabled: true,
                    provider: Some(ProviderId("groq".into())),
                    model: "llama".into(),
                    style: Style::Code,
                    prompts: vec![CleanupPrompt {
                        id: "email".into(),
                        name: "Email".into(),
                        template: "Rewrite as an email: ${output}".into(),
                    }],
                    prompt: Some("email".into()),
                },
            },
            output: Output {
                mode: OutputMode::Type,
                chord: PasteChord::CtrlShiftV,
                restore_clipboard: false,
                prepend_space: true,
                append_space: true,
                per_app: vec![AppOverride {
                    app: AppId("foot".into()),
                    chord: Some(PasteChord::ShiftInsert),
                    cleanup: Some(false),
                    style: Some(Style::Casual),
                    prompt: Some("email".into()),
                }],
            },
            ui: Ui { theme: Theme::Dark, overlay: false, overlay_position: OverlayPosition::Top, reduced_motion: true },
            history: History { retention: Retention::Days30, keep_audio: true },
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
        fn same_leaves(a: &serde_json::Value, b: &serde_json::Value, path: String, out: &mut Vec<String>) {
            match (a, b) {
                (serde_json::Value::Object(a), serde_json::Value::Object(b)) => {
                    for (k, v) in a {
                        same_leaves(v, b.get(k).unwrap_or(&serde_json::Value::Null), format!("{path}.{k}"), out);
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
    fn duplicate_command_chord_rejected() {
        let mut s = Settings::default();
        s.hotkeys.command = Some(Chord(vec![Key::Super, Key::Ctrl]));
        let errs = s.validate().unwrap_err();
        assert_eq!(errs.len(), 1);
        assert_eq!(errs[0].field, "hotkeys.command");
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
        assert_eq!(Settings::default().stt.unload_after, UnloadAfter::Never);
        assert_eq!(UnloadAfter::Never.duration(), None);
        assert_eq!(UnloadAfter::Min5.duration(), Some(std::time::Duration::from_secs(300)));
        assert_eq!(UnloadAfter::Min15.duration(), Some(std::time::Duration::from_secs(900)));
        assert_eq!(UnloadAfter::Hour1.duration(), Some(std::time::Duration::from_secs(3600)));
    }

    fn prompt(id: &str) -> CleanupPrompt {
        CleanupPrompt { id: id.into(), name: id.into(), template: "Clean ${output}".into() }
    }

    fn per_app(prompt: Option<&str>) -> AppOverride {
        AppOverride {
            app: AppId("slack".into()),
            chord: None,
            cleanup: None,
            style: None,
            prompt: prompt.map(Into::into),
        }
    }

    #[test]
    fn prompt_must_exist() {
        let mut s = Settings::default();
        s.text.cleanup.prompt = Some("email".into());
        assert_eq!(s.clone().validate().unwrap_err()[0].field, "text.cleanup.prompt");
        s.text.cleanup.prompts = vec![prompt("email")];
        assert!(s.clone().validate().is_ok());
        s.output.per_app = vec![per_app(Some("slack"))];
        let errs = s.clone().validate().unwrap_err();
        assert_eq!(errs.len(), 1);
        assert_eq!(errs[0].field, "output.per_app");
        s.output.per_app = vec![per_app(Some("email")), per_app(None)];
        assert!(s.validate().is_ok());
    }

    #[test]
    fn duplicate_prompt_ids_rejected() {
        let mut s = Settings::default();
        s.text.cleanup.prompts = vec![prompt("a"), prompt("b"), prompt("a")];
        let errs = s.clone().validate().unwrap_err();
        assert_eq!(errs.len(), 1);
        assert_eq!(errs[0].field, "text.cleanup.prompts");
        assert!(errs[0].message.contains("duplicate"), "{}", errs[0].message);
    }

    #[test]
    fn prompt_template_must_be_non_empty_and_bounded() {
        let mut s = Settings::default();
        s.text.cleanup.prompts = vec![CleanupPrompt { template: "  ".into(), ..prompt("a") }];
        assert_eq!(s.clone().validate().unwrap_err()[0].field, "text.cleanup.prompts");
        s.text.cleanup.prompts = vec![CleanupPrompt { template: "x".repeat(MAX_PROMPT_CHARS + 1), ..prompt("a") }];
        assert!(s.clone().validate().is_err());
        s.text.cleanup.prompts = vec![CleanupPrompt { template: "x".repeat(MAX_PROMPT_CHARS), ..prompt("a") }];
        assert!(s.validate().is_ok());
    }

    #[test]
    fn old_per_app_rows_load_without_prompt() {
        let s: Settings =
            serde_json::from_str(r#"{"output":{"per_app":[{"app":"foot","chord":null,"cleanup":null,"style":null}]}}"#)
                .unwrap();
        assert_eq!(s.output.per_app[0].prompt, None);
    }
}
