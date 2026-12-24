//! Every command of CONTRACTS §5. Bodies are wired in U2.runtime.

use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use vf_core::{
    CapabilityReport, DeviceInfo, DeviceKey, DictationId, DictationRecord, DictionaryEntry, EntryId, EntryStatus,
    ExportFormat, HistoryQuery, LearningMetrics, ModelId, ModelRow, Page, Paths, Provider, ProviderId, ProviderRow,
    Recording, RecordingDetail, RecordingId, Settings, Stats,
};

#[derive(Debug, Clone, Serialize, Deserialize, specta::Type)]
pub struct AppError {
    pub code: String,
    pub message: String,
}

impl AppError {
    pub fn new(code: &str, message: impl Into<String>) -> AppError {
        AppError { code: code.into(), message: message.into() }
    }
}

impl From<anyhow::Error> for AppError {
    fn from(e: anyhow::Error) -> AppError {
        AppError::new("internal", format!("{e:#}"))
    }
}

type Res<T> = Result<T, AppError>;

fn unimplemented<T>() -> Res<T> {
    Err(AppError::new("unimplemented", "not wired yet"))
}

// settings
#[tauri::command]
pub async fn get_settings() -> Res<Settings> {
    unimplemented()
}
#[tauri::command]
pub async fn set_settings(settings: Settings) -> Res<Settings> {
    let _ = settings;
    unimplemented()
}

// system
#[tauri::command]
pub async fn get_capabilities() -> Res<CapabilityReport> {
    unimplemented()
}
#[tauri::command]
pub async fn get_paths() -> Res<Paths> {
    unimplemented()
}
#[tauri::command]
pub async fn reset_all(confirm: String) -> Res<()> {
    let _ = confirm;
    unimplemented()
}

// dictation
#[tauri::command]
pub async fn dictation_start() -> Res<()> {
    unimplemented()
}
#[tauri::command]
pub async fn dictation_stop() -> Res<()> {
    unimplemented()
}
#[tauri::command]
pub async fn dictation_cancel() -> Res<()> {
    unimplemented()
}
#[tauri::command]
pub async fn paste_last() -> Res<()> {
    unimplemented()
}

// audio
#[tauri::command]
pub async fn list_devices() -> Res<Vec<DeviceInfo>> {
    unimplemented()
}
#[tauri::command]
pub async fn mic_test(on: bool) -> Res<()> {
    let _ = on;
    unimplemented()
}

// models
#[tauri::command]
pub async fn list_models() -> Res<Vec<ModelRow>> {
    unimplemented()
}
#[tauri::command]
pub async fn download_model(id: ModelId) -> Res<()> {
    let _ = id;
    unimplemented()
}
#[tauri::command]
pub async fn cancel_download(id: ModelId) -> Res<()> {
    let _ = id;
    unimplemented()
}
#[tauri::command]
pub async fn delete_model(id: ModelId) -> Res<()> {
    let _ = id;
    unimplemented()
}
#[tauri::command]
pub async fn select_model(id: ModelId) -> Res<()> {
    let _ = id;
    unimplemented()
}
#[tauri::command]
pub async fn import_model_file(path: PathBuf) -> Res<ModelRow> {
    let _ = path;
    unimplemented()
}

// history
#[tauri::command]
pub async fn history_list(query: HistoryQuery) -> Res<Page<DictationRecord>> {
    let _ = query;
    unimplemented()
}
/// Returns the dictionary entries this edit taught.
#[tauri::command]
pub async fn history_edit(id: DictationId, fin: String) -> Res<Vec<DictionaryEntry>> {
    let _ = (id, fin);
    unimplemented()
}
#[tauri::command]
pub async fn history_delete(id: DictationId) -> Res<()> {
    let _ = id;
    unimplemented()
}
#[tauri::command]
pub async fn stats() -> Res<Stats> {
    unimplemented()
}
#[tauri::command]
pub async fn learning_metrics() -> Res<LearningMetrics> {
    unimplemented()
}

// dictionary
#[tauri::command]
pub async fn dictionary_list() -> Res<Vec<DictionaryEntry>> {
    unimplemented()
}
#[tauri::command]
pub async fn dictionary_upsert(entry: DictionaryEntry) -> Res<DictionaryEntry> {
    let _ = entry;
    unimplemented()
}
#[tauri::command]
pub async fn dictionary_set_status(id: EntryId, status: EntryStatus) -> Res<()> {
    let _ = (id, status);
    unimplemented()
}
#[tauri::command]
pub async fn dictionary_delete(id: EntryId) -> Res<()> {
    let _ = id;
    unimplemented()
}

// providers
#[tauri::command]
pub async fn providers_list() -> Res<Vec<ProviderRow>> {
    unimplemented()
}
#[tauri::command]
pub async fn provider_upsert(provider: Provider, api_key: Option<String>) -> Res<()> {
    let _ = (provider, api_key);
    unimplemented()
}
#[tauri::command]
pub async fn provider_delete(id: ProviderId) -> Res<()> {
    let _ = id;
    unimplemented()
}
/// Round-trip latency in ms.
#[tauri::command]
pub async fn provider_test(id: ProviderId) -> Res<u64> {
    let _ = id;
    unimplemented()
}
#[tauri::command]
pub async fn provider_models(id: ProviderId) -> Res<Vec<String>> {
    let _ = id;
    unimplemented()
}

// meetings
#[tauri::command]
pub async fn meeting_sources() -> Res<Vec<DeviceInfo>> {
    unimplemented()
}
#[tauri::command]
pub async fn meeting_start(mic: Option<DeviceKey>, loopback: Option<DeviceKey>) -> Res<RecordingId> {
    let _ = (mic, loopback);
    unimplemented()
}
#[tauri::command]
pub async fn meeting_pause() -> Res<()> {
    unimplemented()
}
#[tauri::command]
pub async fn meeting_resume() -> Res<()> {
    unimplemented()
}
#[tauri::command]
pub async fn meeting_stop() -> Res<Recording> {
    unimplemented()
}
#[tauri::command]
pub async fn recordings_list() -> Res<Vec<Recording>> {
    unimplemented()
}
#[tauri::command]
pub async fn recording_get(id: RecordingId) -> Res<RecordingDetail> {
    let _ = id;
    unimplemented()
}
#[tauri::command]
pub async fn recording_update(id: RecordingId, title: Option<String>, notes: Option<String>) -> Res<Recording> {
    let _ = (id, title, notes);
    unimplemented()
}
#[tauri::command]
pub async fn recording_delete(id: RecordingId) -> Res<()> {
    let _ = id;
    unimplemented()
}
#[tauri::command]
pub async fn recording_transcribe(id: RecordingId, model: Option<ModelId>) -> Res<()> {
    let _ = (id, model);
    unimplemented()
}
#[tauri::command]
pub async fn recording_summarize(id: RecordingId) -> Res<()> {
    let _ = id;
    unimplemented()
}
#[tauri::command]
pub async fn recording_cancel_job(id: RecordingId) -> Res<()> {
    let _ = id;
    unimplemented()
}
#[tauri::command]
pub async fn recording_export(id: RecordingId, format: ExportFormat) -> Res<PathBuf> {
    let _ = (id, format);
    unimplemented()
}
#[tauri::command]
pub async fn recording_import(path: PathBuf) -> Res<Recording> {
    let _ = path;
    unimplemented()
}

// app
#[tauri::command]
pub async fn open_dashboard(app: tauri::AppHandle, route: String) -> Res<()> {
    crate::windows::open_dashboard(&app, &route).map_err(|e| AppError::new("window", e.to_string()))
}
#[tauri::command]
pub async fn quit(app: tauri::AppHandle) -> Res<()> {
    app.exit(0);
    Ok(())
}
