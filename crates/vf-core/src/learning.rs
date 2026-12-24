use crate::{AppId, DictationId, EntryId, InjectMethod, ModelId, Outcome, PasteChord};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, specta::Type)]
pub enum EntryKind {
    Vocab,
    Replacement,
    Snippet,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, specta::Type)]
pub enum EntrySource {
    Manual,
    HistoryEdit,
    FixLast,
    Import,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, specta::Type)]
pub enum EntryStatus {
    Candidate,
    Active,
    Rejected,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, specta::Type)]
pub struct DictionaryEntry {
    pub id: EntryId,
    pub term: String,
    pub heard_as: Vec<String>,
    pub kind: EntryKind,
    pub expansion: Option<String>,
    pub apps: Vec<AppId>,
    pub source: EntrySource,
    pub status: EntryStatus,
    pub stt_bias: bool,
    pub case_sensitive: bool,
    pub hits: u32,
    pub misses: u32,
    pub created_at: String,
    pub last_used_at: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub enum MatchMode {
    /// Rows from before fuzzy matching was removed say `Fuzzy`.
    #[serde(alias = "Fuzzy")]
    WordCi,
    Exact,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub enum RulePhase {
    PostStt,
    PostLlm,
    Both,
}

impl RulePhase {
    pub fn runs_in(self, pass: RulePhase) -> bool {
        self == RulePhase::Both || self == pass
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, specta::Type)]
pub struct ReplacementRule {
    pub id: i64,
    pub entry: Option<EntryId>,
    pub pattern: String,
    pub mode: MatchMode,
    pub replace: String,
    pub apps: Vec<AppId>,
    pub priority: i32,
    pub phase: RulePhase,
    pub status: EntryStatus,
    pub hit_count: u32,
    pub last_hit_at: Option<String>,
}

/// A spelling the user has not said yes or no to: write `term` where `heard` was transcribed. It is a `Candidate`
/// rule, so nothing uses it yet.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub struct Suggestion {
    /// The rule's id.
    pub id: i64,
    pub entry: EntryId,
    pub heard: String,
    pub term: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub enum EditOp {
    Sub { from: String, to: String, at: u32 },
    Ins { to: String, at: u32 },
    Del { from: String, at: u32 },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub enum Stage {
    Stt,
    Rules,
    Llm,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, specta::Type)]
pub struct CorrectionEvent {
    pub dictation: DictationId,
    pub via: EntrySource,
    pub pasted: String,
    pub fin: String,
    pub ops: Vec<EditOp>,
    pub edit_distance_words: u32,
    pub edit_rate: f32,
    pub stage: Stage,
    pub created_at: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, specta::Type)]
pub enum Delivery {
    /// The window the user spoke to read the text. Rows from before `Sent` say this for every paste, and rows from
    /// before Type mode was removed say `Typed`.
    #[serde(alias = "Typed")]
    Pasted { method: InjectMethod },
    /// The keys went out and the text was read, or this desktop cannot see reads. It does not say by whom.
    Sent { method: InjectMethod },
    /// On the clipboard, as asked.
    Copied { reason: String },
    /// It should have been pasted and is on the clipboard instead. `press` is the key that pastes it by hand. `rest`:
    /// the first parts of a long text went out, and the clipboard has what comes after them.
    NotPasted { reason: String, press: PasteChord, rest: bool },
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, specta::Type)]
pub struct DictationRecord {
    pub id: Option<DictationId>,
    pub created_at: String,
    pub app: Option<AppId>,
    pub raw: String,
    pub after_rules: String,
    pub after_llm: Option<String>,
    pub pasted: String,
    pub fin: Option<String>,
    pub edit_rate: Option<f32>,
    pub audio_ms: u64,
    pub stt_model: ModelId,
    pub llm_model: Option<String>,
    pub t_stt_ms: u64,
    pub t_tail_ms: u64,
    pub t_rules_ms: u64,
    pub t_llm_ms: Option<u64>,
    pub t_paste_ms: u64,
    pub delivery: Delivery,
    /// Starred in history; the retention sweep keeps it.
    #[serde(default)]
    pub saved: bool,
    /// `None` while the take is recorded or processed. `delivery` means something only after `Delivered`.
    #[serde(default)]
    pub outcome: Option<Outcome>,
    /// Set on takes 2.0 recorded: their audio goes a day after this.
    #[serde(default)]
    pub ended_at: Option<String>,
    /// The audio can be played and tried again.
    #[serde(default)]
    pub has_audio: bool,
    /// Where the speaker paused, for paragraphs. Empty for rows from before schema 4.
    #[serde(default)]
    pub pauses: Vec<Pause>,
    #[serde(default)]
    pub sent_to: SentTo,
}

/// Where the text of a take went, besides the app the user spoke to. It is stored before the request goes out, so it is
/// true also when no answer came or VoiceFlow closed meanwhile. The audio never goes anywhere.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize, specta::Type)]
pub enum SentTo {
    /// Nobody wrote it down: a row from before schema 6.
    #[default]
    Unknown,
    /// It stayed on this computer.
    Nobody,
    /// The service's name, as in Settings.
    Service(String),
}

/// A pause in a take.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub struct Pause {
    /// How many words of `DictationRecord::raw` were said before it.
    pub word: u32,
    /// When the voice came back, from the start of the audio.
    pub at_ms: u64,
}
