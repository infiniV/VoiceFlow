#![allow(unused_variables, dead_code)] // W0 stub: U1.store removes this.
//! SQLite store (CONTRACTS §6): migrations on `user_version`, one repo per table, and the v1 importer.

use std::path::{Path, PathBuf};
use vf_core::{
    CorrectionEvent, DictationId, DictationRecord, DictionaryEntry, EntryId, EntryStatus, HistoryQuery, MeetingSegment,
    Page, Provider, ProviderId, Recording, RecordingId, ReplacementRule, Result, Retention, Settings, Stats,
};

/// One WAL database. `Send + Sync`; every method is short and blocking.
pub struct Store {}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct ImportReport {
    pub dictations: u32,
    pub recordings: u32,
    pub segments: u32,
    pub settings: bool,
    /// The mapped v1 settings, when there were any.
    pub v1_settings: Option<Settings>,
    /// v1 LLM presets that had a keyring entry to move (`VoiceFlow / llm:<preset>`), with their new provider ids.
    pub keyring: Vec<(String, ProviderId)>,
}

impl Store {
    /// Opens or creates the database and runs pending migrations.
    pub fn open(path: &Path) -> Result<Store> {
        todo!()
    }

    pub fn open_in_memory() -> Result<Store> {
        todo!()
    }

    pub fn meta(&self, key: &str) -> Result<Option<String>> {
        todo!()
    }
    pub fn set_meta(&self, key: &str, value: &str) -> Result<()> {
        todo!()
    }

    // settings
    /// The stored document, or `Settings::default()` when there is none.
    pub fn settings(&self) -> Result<Settings> {
        todo!()
    }
    pub fn save_settings(&self, s: &Settings) -> Result<()> {
        todo!()
    }

    // dictations
    pub fn insert_dictation(&self, d: &DictationRecord, audio_path: Option<&Path>) -> Result<DictationId> {
        todo!()
    }
    pub fn dictation(&self, id: DictationId) -> Result<Option<DictationRecord>> {
        todo!()
    }
    pub fn last_dictation(&self) -> Result<Option<DictationRecord>> {
        todo!()
    }
    /// Newest first; `search` runs FTS over pasted and fin.
    pub fn list_dictations(&self, q: &HistoryQuery) -> Result<Page<DictationRecord>> {
        todo!()
    }
    pub fn set_fin(&self, id: DictationId, fin: &str, edit_rate: f32) -> Result<()> {
        todo!()
    }
    pub fn delete_dictation(&self, id: DictationId) -> Result<()> {
        todo!()
    }
    /// Deletes rows older than the retention window relative to `now` (RFC 3339) and returns their audio paths.
    pub fn apply_retention(&self, retention: Retention, now: &str) -> Result<Vec<PathBuf>> {
        todo!()
    }
    pub fn stats(&self, today: &str) -> Result<Stats> {
        todo!()
    }
    /// Edit rates of the last `n` dictations that have a `fin`.
    pub fn recent_edit_rates(&self, n: u32) -> Result<Vec<f32>> {
        todo!()
    }

    // dictionary
    pub fn dictionary(&self) -> Result<Vec<DictionaryEntry>> {
        todo!()
    }
    /// Inserts when `id` is 0, else updates. Returns the id.
    pub fn upsert_entry(&self, e: &DictionaryEntry) -> Result<EntryId> {
        todo!()
    }
    pub fn set_entry_status(&self, id: EntryId, status: EntryStatus) -> Result<()> {
        todo!()
    }
    pub fn delete_entry(&self, id: EntryId) -> Result<()> {
        todo!()
    }

    // rules
    pub fn rules(&self) -> Result<Vec<ReplacementRule>> {
        todo!()
    }
    /// Inserts when `id` is 0, else updates. Returns the id.
    pub fn upsert_rule(&self, r: &ReplacementRule) -> Result<i64> {
        todo!()
    }
    pub fn record_rule_hits(&self, ids: &[i64], now: &str) -> Result<()> {
        todo!()
    }

    // corrections
    pub fn insert_correction(&self, c: &CorrectionEvent) -> Result<i64> {
        todo!()
    }
    pub fn corrections(&self, limit: u32) -> Result<Vec<CorrectionEvent>> {
        todo!()
    }

    // providers
    pub fn providers(&self) -> Result<Vec<Provider>> {
        todo!()
    }
    pub fn upsert_provider(&self, p: &Provider) -> Result<()> {
        todo!()
    }
    pub fn delete_provider(&self, id: &ProviderId) -> Result<()> {
        todo!()
    }

    // recordings
    /// Inserts with a new id (the given id is ignored) and returns it.
    pub fn insert_recording(&self, r: &Recording) -> Result<RecordingId> {
        todo!()
    }
    pub fn update_recording(&self, r: &Recording) -> Result<()> {
        todo!()
    }
    pub fn recording(&self, id: RecordingId) -> Result<Option<Recording>> {
        todo!()
    }
    pub fn recordings(&self) -> Result<Vec<Recording>> {
        todo!()
    }
    pub fn delete_recording(&self, id: RecordingId) -> Result<()> {
        todo!()
    }
    pub fn set_segments(&self, id: RecordingId, segs: &[MeetingSegment]) -> Result<()> {
        todo!()
    }
    pub fn segments(&self, id: RecordingId) -> Result<Vec<MeetingSegment>> {
        todo!()
    }

    /// Imports `~/.VoiceFlow/VoiceFlow.db` once (CONTRACTS §6). Opens it read-only and never writes to it.
    pub fn import_v1(&self, v1_db: &Path) -> Result<ImportReport> {
        todo!()
    }
}
