use crate::core::{self, ActiveMeeting, Core, lock, now_iso};
use crate::events::{LearnedEvent, LevelEvent, ModelEvent, PillEvent};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use std::sync::Arc;
use tauri::{AppHandle, Manager};
use tauri_specta::Event;
use vf_core::{
    CapabilityReport, CorrectionEvent, DeviceInfo, DeviceKey, DeviceKind, DictationId, DictationRecord,
    DictionaryEntry, EngineInfo, EntryId, EntrySource, EntryStatus, ExportFormat, HistoryQuery, JobKind, JobState,
    LearningMetrics, ModelId, ModelRow, ModelStatus, Page, Paths, Provider, ProviderId, ProviderRow, Recording,
    RecordingDetail, RecordingId, RecordingState, Settings, Stage, Stats, SttOptions, Suggestion, Updates,
};
use vf_meetings::{Job, Speech};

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
        let offline = matches!(e.downcast_ref(), Some(vf_net::Error::Offline))
            || matches!(e.downcast_ref(), Some(vf_llm::LlmError::Offline));
        AppError::new(if offline { OFFLINE } else { "internal" }, format!("{e:#}"))
    }
}

type Res<T> = Result<T, AppError>;

/// Held while many of the user's files are copied in or erased.
pub static FILES: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

/// Says no at once, where a job in the background could only fail later.
pub fn online() -> Res<()> {
    vf_net::allowed().map_err(|e| AppError::new(OFFLINE, e.to_string()))
}

/// The code of every error that comes from the offline switch.
const OFFLINE: &str = "offline";

fn not_found(what: &str) -> AppError {
    AppError::new("not_found", format!("{what} not found"))
}

#[tauri::command]
pub async fn get_settings(app: AppHandle) -> Res<Settings> {
    Ok(core::get(&app).settings())
}

#[tauri::command]
pub async fn set_settings(app: AppHandle, settings: Settings) -> Res<Settings> {
    let core = core::get(&app);
    let new = settings.validate().map_err(|errs| {
        let msg = errs.iter().map(|e| format!("{}: {}", e.field, e.message)).collect::<Vec<_>>().join("; ");
        AppError::new("invalid", msg)
    })?;
    let old = core.settings();
    if new.general.launch_at_login && !old.general.launch_at_login && !vf_core::Profile::current().starts_at_login() {
        return Err(AppError::new("dev_build", "Only an installed VoiceFlow can start when you log in"));
    }
    core.put_settings(new.clone())?;
    settings_changed(&core, &old, &new).await;
    if old.stt.model != new.stt.model || old.stt.compute != new.stt.compute {
        load_chosen(core);
    }
    Ok(new)
}

/// Loads the chosen speech model in the background, if it is on disk.
pub fn load_chosen(core: Arc<Core>) {
    tauri::async_runtime::spawn(async move {
        if let Err(e) = core.load_chosen_model().await {
            log::error!("{e:#}");
        }
    });
}

/// Brings everything but the speech model in line with new settings.
pub async fn settings_changed(core: &Arc<Core>, old: &Settings, new: &Settings) {
    if old.hotkeys != new.hotkeys
        && let Some(h) = core.hotkeys.lock().await.as_ref()
        && let Err(e) = h.update(&new.hotkeys).await
    {
        log::warn!("rebinding hotkeys: {e:#}");
    }
    if old.general.updates != new.general.updates {
        crate::updates::settings_changed(core);
    }
    if old.ui.overlay != new.ui.overlay {
        crate::windows::sync_overlay(core);
    }
    if old.audio.input != new.audio.input {
        let c = core.clone();
        tauri::async_runtime::spawn_blocking(move || core::reopen_mic(&c));
    }
    if old.general.launch_at_login != new.general.launch_at_login
        && let Some(al) = core.app.try_state::<tauri_plugin_autostart::AutoLaunchManager>()
    {
        let r = if new.general.launch_at_login { al.enable() } else { al.disable() };
        if let Err(e) = r {
            log::warn!("autostart: {e}");
        }
    }
}

#[tauri::command]
pub async fn get_capabilities(app: AppHandle) -> Res<CapabilityReport> {
    Ok(core::get(&app).report())
}

/// Opens the page of the system's own settings that a `Fix::OpenSettings` names.
#[tauri::command]
pub async fn open_system_settings(pane: String) -> Res<()> {
    vf_platform::permission::open_settings(&pane).map_err(|e| {
        log::warn!("opening the system settings: {e:#}");
        AppError::new("no_settings", "System Settings didn't open. Open it yourself and go to Privacy & Security")
    })
}

/// Has the desktop ask whether VoiceFlow may paste (GNOME and KDE), and waits for the answer.
#[tauri::command]
pub async fn allow_paste(app: AppHandle) -> Res<bool> {
    let core = core::get(&app);
    let allowed = core.output.ask_to_paste().await.map_err(|e| {
        log::warn!("asking for permission to paste: {e:#}");
        AppError::new("no_question", "The desktop didn't answer. Start VoiceFlow again and try once more")
    })?;
    crate::events::CapabilitiesEvent(core.report()).emit(&app).ok();
    Ok(allowed)
}

/// The dictation engine as loaded right now: model and backend ("cpu", "vulkan:<GPU name>", "metal"). None when
/// no model is loaded (not selected yet, or unloaded while idle).
#[tauri::command]
pub async fn engine_info(app: AppHandle) -> Res<Option<EngineInfo>> {
    Ok(core::get(&app).stt.info())
}

#[tauri::command]
pub async fn get_paths(app: AppHandle) -> Res<Paths> {
    Ok(core::get(&app).paths.clone())
}

/// What the app has to tell the user about their files since it started, one sentence each.
#[tauri::command]
pub async fn notices(app: AppHandle) -> Res<Vec<String>> {
    Ok(lock(&core::get(&app).notices).clone())
}

/// Is there a history of VoiceFlow 1 on this computer that has not been copied yet?
#[tauri::command]
pub async fn v1_waiting(app: AppHandle) -> Res<bool> {
    Ok(core::v1_waiting(&core::get(&app)).is_some())
}

#[derive(Debug, Clone, Serialize, Deserialize, specta::Type)]
pub struct V1Import {
    pub dictations: u32,
    pub meetings: u32,
}

/// Copies the history of VoiceFlow 1, only when the user asks. Nothing in its folder changes.
#[tauri::command]
pub async fn import_v1(app: AppHandle) -> Res<V1Import> {
    let _one = FILES.try_lock().map_err(|_| AppError::new("busy", "VoiceFlow is already copying them"))?;
    let core = core::get(&app);
    let v1 = core::v1_waiting(&core).ok_or_else(|| not_found("an older VoiceFlow's history"))?;
    let c = core.clone();
    let report = tauri::async_runtime::spawn_blocking(move || core::import_v1(&c, &v1))
        .await
        .map_err(|e| anyhow::anyhow!("{e}"))??;
    if report.settings
        && let Some(s) = report.v1_settings
    {
        set_settings(app, s).await?;
    }
    Ok(V1Import { dictations: report.dictations, meetings: report.recordings })
}

/// Erases everything VoiceFlow keeps, the speech models only with `models`. `busy` while something is recorded.
#[tauri::command]
pub async fn reset_all(app: AppHandle, confirm: String, models: bool) -> Res<crate::reset::Erased> {
    if confirm != "RESET" {
        return Err(AppError::new("invalid", "type RESET to confirm"));
    }
    crate::reset::all(&core::get(&app), models).await
}

/// The whole problem report, for the user to read. Nothing the user said is in it.
#[tauri::command]
pub async fn report_text(app: AppHandle) -> Res<String> {
    Ok(crate::report::text(&core::get(&app)))
}

/// Writes the report the user was shown last to a file of their choice.
#[tauri::command]
pub async fn report_save(path: PathBuf) -> Res<()> {
    crate::report::save(&path)
}

/// Did VoiceFlow crash the last time it ran?
#[tauri::command]
pub async fn crashed_before() -> Res<bool> {
    Ok(crate::crash::before())
}

/// Which version this is, whether there is a newer one, and what the updater is doing.
#[tauri::command]
pub async fn updates(app: AppHandle) -> Res<Updates> {
    Ok(crate::updates::now(&core::get(&app)))
}

/// Looks for a new version now and downloads it. `UpdateEvent` tells how it goes.
#[tauri::command]
pub async fn update_check(app: AppHandle) -> Res<()> {
    crate::updates::check(&core::get(&app))
}

/// Installs the version that is ready and starts it. `busy` while something is dictated, recorded or written down.
#[tauri::command]
pub async fn update_install(app: AppHandle) -> Res<()> {
    crate::updates::install(&core::get(&app)).await
}

#[tauri::command]
pub async fn dictation_start(app: AppHandle) -> Res<()> {
    core::get(&app).send(vf_core::Event::CliStart);
    Ok(())
}
#[tauri::command]
pub async fn dictation_stop(app: AppHandle) -> Res<()> {
    core::get(&app).send(vf_core::Event::CliStop);
    Ok(())
}
#[tauri::command]
pub async fn dictation_cancel(app: AppHandle) -> Res<()> {
    core::get(&app).send(vf_core::Event::Cancel);
    Ok(())
}

/// What the pill shows now. The overlay page asks when it loads, because it has missed every event before that.
#[tauri::command]
pub async fn pill_state(app: AppHandle) -> Res<PillEvent> {
    Ok(crate::pill::now(&core::get(&app)))
}

pub async fn paste_last_impl(core: &Core) -> Res<()> {
    let last = core.store.last_dictation()?.ok_or_else(|| not_found("last dictation"))?;
    let text = last.fin.unwrap_or(last.pasted);
    let target = core.output.focused();
    let delivery = core.output.deliver(&text, target.as_ref(), &core.settings().output).await?;
    crate::pill::pasted_again(core, &delivery, target.and_then(|w| w.app).as_ref());
    Ok(())
}

#[tauri::command]
pub async fn paste_last(app: AppHandle) -> Res<()> {
    paste_last_impl(&core::get(&app)).await
}

#[tauri::command]
pub async fn list_devices() -> Res<Vec<DeviceInfo>> {
    Ok(tauri::async_runtime::spawn_blocking(vf_audio::list_devices).await.map_err(|e| anyhow::anyhow!("{e}"))??)
}

#[tauri::command]
pub async fn mic_test(app: AppHandle, on: bool) -> Res<()> {
    let core = core::get(&app);
    if !on {
        if let Some(id) = lock(&core.mic_test).take() {
            core.mics.stop(id);
        }
        return Ok(());
    }
    if lock(&core.mic_test).is_some() {
        return Ok(());
    }
    let (tx, mut rx) = tokio::sync::mpsc::channel::<vf_core::PcmChunk>(64);
    let id = core.mics.start_test(tx).ok_or_else(|| AppError::new("busy", "a dictation is running"))?;
    *lock(&core.mic_test) = Some(id);
    // The microphone may still have to open, or was connected only now: then the devices are listed afresh.
    if !matches!(tokio::time::timeout(std::time::Duration::from_secs(5), rx.recv()).await, Ok(Some(_))) {
        core.mics.stop(id);
        if lock(&core.mic_test).take_if(|t| *t == id).is_none() {
            // Switched off while it was opening.
            return Ok(());
        }
        return Err(AppError::new("no_mic", core.mics.error().unwrap_or_else(|| "no microphone is open".into())));
    }
    tauri::async_runtime::spawn(async move {
        let mut meter = vf_audio::LevelMeter::new(30);
        while let Some(chunk) = rx.recv().await {
            if let Some(rms) = meter.feed(&chunk.samples, std::time::Instant::now()) {
                LevelEvent { rms }.emit(&core.app).ok();
            }
        }
        // Stopped, or a dictation has the microphone now.
        lock(&core.mic_test).take_if(|t| *t == id);
    });
    Ok(())
}

fn row(core: &Core, spec: vf_core::ModelSpec, selected: &ModelId) -> ModelRow {
    let status = core.downloader.status(&spec);
    let selected = &spec.id == selected;
    ModelRow { spec, status, selected }
}

#[tauri::command]
pub async fn list_models(app: AppHandle) -> Res<Vec<ModelRow>> {
    let core = core::get(&app);
    let sel = core.settings().stt.model;
    Ok(core.models().into_iter().map(|m| row(&core, m, &sel)).collect())
}

async fn download(core: Arc<Core>, spec: vf_core::ModelSpec) -> anyhow::Result<()> {
    for spec in [vf_stt::catalog::vad(), spec] {
        let (tx, mut rx) = tokio::sync::mpsc::channel::<ModelStatus>(16);
        let (c, id) = (core.clone(), spec.id.clone());
        let fwd = tauri::async_runtime::spawn(async move {
            while let Some(status) = rx.recv().await {
                ModelEvent { id: id.clone(), status }.emit(&c.app).ok();
            }
        });
        let r = core.downloader.download(&spec, tx).await;
        let _ = fwd.await;
        let status = match &r {
            Ok(_) => ModelStatus::Ready,
            Err(e) => ModelStatus::Failed { error: format!("{e:#}") },
        };
        ModelEvent { id: spec.id.clone(), status }.emit(&core.app).ok();
        r?;
    }
    Ok(())
}

#[tauri::command]
pub async fn download_model(app: AppHandle, id: ModelId) -> Res<()> {
    let core = core::get(&app);
    let spec = core.model(&id).ok_or_else(|| not_found("model"))?;
    online()?;
    tauri::async_runtime::spawn(async move {
        if let Err(e) = download(core.clone(), spec.clone()).await {
            log::error!("download {}: {e:#}", id.0);
            // The voice detector comes first. When that one fails, the model the user asked for has failed too, unless
            // this was a second press while the first is still under way.
            let busy = |s: &vf_core::ModelSpec| matches!(core.downloader.status(s), ModelStatus::Downloading { .. });
            if !busy(&vf_stt::catalog::vad()) && !busy(&spec) {
                ModelEvent { id, status: ModelStatus::Failed { error: format!("{e:#}") } }.emit(&core.app).ok();
            }
            return;
        }
        if core.settings().stt.model == id
            && let Err(e) = core.load_chosen_model().await
        {
            log::error!("{e:#}");
        }
        crate::take::recover::write_waiting(&core).await;
    });
    Ok(())
}

#[tauri::command]
pub async fn cancel_download(app: AppHandle, id: ModelId) -> Res<()> {
    core::get(&app).downloader.cancel(&id);
    Ok(())
}

#[tauri::command]
pub async fn delete_model(app: AppHandle, id: ModelId) -> Res<()> {
    let core = core::get(&app);
    let spec = core.model(&id).ok_or_else(|| not_found("model"))?;
    core.downloader.delete(&spec)?;
    ModelEvent { id, status: ModelStatus::Missing }.emit(&app).ok();
    Ok(())
}

/// Selects `id`. When it is on disk this returns after it is loaded; otherwise it starts the download.
#[tauri::command]
pub async fn select_model(app: AppHandle, id: ModelId) -> Res<()> {
    let core = core::get(&app);
    let spec = core.model(&id).ok_or_else(|| not_found("model"))?;
    let vad_ready = matches!(core.downloader.status(&vf_stt::catalog::vad()), ModelStatus::Ready);
    let here = matches!(core.downloader.status(&spec), ModelStatus::Ready) && vad_ready;
    if !here {
        // Before the choice is stored: the model in use must not give way to one that can't come.
        online()?;
    }
    let mut s = core.settings();
    s.stt.model = id.clone();
    core.put_settings(s)?;
    if here {
        core.load_chosen_model().await?;
    } else {
        download_model(app, id).await?;
    }
    Ok(())
}

#[tauri::command]
pub async fn import_model_file(app: AppHandle, path: PathBuf) -> Res<ModelRow> {
    let core = core::get(&app);
    let spec = vf_stt::import_model_file(&core.paths.models, &path)?;
    Ok(row(&core, spec, &core.settings().stt.model))
}

#[tauri::command]
pub async fn history_list(app: AppHandle, query: HistoryQuery) -> Res<Page<DictationRecord>> {
    let page = core::get(&app).store.list_dictations(&query)?;
    log::debug!("history_list: {} of {}", page.items.len(), page.total);
    Ok(page)
}

/// Returns the spellings this edit suggests. None applies until `suggestion_answer` says yes.
#[tauri::command]
pub async fn history_edit(app: AppHandle, id: DictationId, fin: String) -> Res<Vec<Suggestion>> {
    let core = core::get(&app);
    learn_edit(&core.store, id, &fin, EntrySource::HistoryEdit)
}

/// Everything a correction changes: the suggestions, the `corrections` row, and `fin`.
pub(crate) fn learn_edit(
    store: &vf_store::Store,
    id: DictationId,
    fin: &str,
    via: EntrySource,
) -> Res<Vec<Suggestion>> {
    let rec = store.dictation(id)?.ok_or_else(|| not_found("dictation"))?;
    let now = now_iso();
    let ops = vf_text::learn::align(&rec.pasted, fin);
    let edit_rate = vf_text::metrics::edit_rate(&rec.pasted, fin);
    let l = vf_text::learn::observe(&ops, &store.dictionary()?, &store.rules()?, via, &now);
    let suggested = store.save_learned(&l.entries, &l.rules, &l.asked)?;
    let stage = if rec.after_llm.is_some() {
        Stage::Llm
    } else if rec.after_rules != rec.raw {
        Stage::Rules
    } else {
        Stage::Stt
    };
    store.insert_correction(&CorrectionEvent {
        dictation: id,
        via,
        pasted: rec.pasted.clone(),
        fin: fin.to_owned(),
        edit_distance_words: vf_text::metrics::word_distance(&rec.pasted, fin),
        ops,
        edit_rate,
        stage,
        created_at: now,
    })?;
    store.set_fin(id, fin, edit_rate)?;
    Ok(suggested)
}

fn still_running() -> AppError {
    AppError::new("busy", "this dictation is still running")
}

/// Deletes the row and its audio. `busy` while the take is still running.
#[tauri::command]
pub async fn history_delete(app: AppHandle, id: DictationId) -> Res<()> {
    let core = core::get(&app);
    if core.store.dictation(id)?.is_some_and(|d| d.outcome.is_none()) {
        return Err(still_running());
    }
    core.store.delete_dictation(id)?;
    Ok(())
}

#[tauri::command]
pub async fn stats(app: AppHandle) -> Res<Stats> {
    let stats = core::get(&app).store.stats(&now_iso())?;
    log::debug!("stats: {stats:?}");
    Ok(stats)
}

#[tauri::command]
pub async fn learning_metrics(app: AppHandle) -> Res<LearningMetrics> {
    let core = core::get(&app);
    let rates = core.store.recent_edit_rates(100)?;
    let corrections = core.store.corrections(500)?;
    let rules = core.store.rules()?;
    let mean = if rates.is_empty() { 0.0 } else { rates.iter().sum::<f32>() / rates.len() as f32 };
    Ok(LearningMetrics {
        edits_per_100_words: mean * 100.0,
        zero_edit_rate: vf_text::metrics::zero_edit_rate(&rates),
        repeat_error_rate: vf_text::metrics::repeat_error_rate(&corrections),
        active_rules: rules.iter().filter(|r| r.status == EntryStatus::Active).count() as u32,
        candidates: core.store.suggestions()?.len() as u32,
        window: rates.len() as u32,
    })
}

#[tauri::command]
pub async fn dictionary_list(app: AppHandle) -> Res<Vec<DictionaryEntry>> {
    Ok(core::get(&app).store.dictionary()?)
}

/// `id <= 0` inserts. Every heard form gets a rule, and a removed heard form loses its rule.
#[tauri::command]
pub async fn dictionary_upsert(app: AppHandle, entry: DictionaryEntry) -> Res<DictionaryEntry> {
    let mut entry = entry;
    if entry.id.0 <= 0 {
        entry.id = EntryId(0);
        if entry.created_at.is_empty() {
            entry.created_at = now_iso();
        }
    }
    Ok(core::get(&app).store.save_entry(&entry)?)
}

#[tauri::command]
pub async fn dictionary_set_status(app: AppHandle, id: EntryId, status: EntryStatus) -> Res<()> {
    Ok(core::get(&app).store.set_entry_status(id, status)?)
}

/// Spellings learned from corrections that wait for a yes or no, newest first.
#[tauri::command]
pub async fn suggestions_list(app: AppHandle) -> Res<Vec<Suggestion>> {
    Ok(core::get(&app).store.suggestions()?)
}

/// `yes` uses the spelling from the next dictation on and emits `LearnedEvent`; no never suggests that pair again.
#[tauri::command]
pub async fn suggestion_answer(app: AppHandle, id: i64, yes: bool) -> Res<DictionaryEntry> {
    let core = core::get(&app);
    let entry = core.store.answer_suggestion(id, yes)?;
    log::info!("suggestion {id}: {}", if yes { "accepted" } else { "refused" });
    if yes {
        LearnedEvent(entry.clone()).emit(&core.app).ok();
    }
    Ok(entry)
}

#[tauri::command]
pub async fn dictionary_delete(app: AppHandle, id: EntryId) -> Res<()> {
    Ok(core::get(&app).store.delete_entry(id)?)
}

#[tauri::command]
pub async fn providers_list(app: AppHandle) -> Res<Vec<ProviderRow>> {
    let core = core::get(&app);
    let presets = vf_llm::presets();
    let stored = core.store.providers()?;
    let mut rows: Vec<ProviderRow> = Vec::new();
    for p in stored.iter().cloned().chain(presets.iter().filter(|p| !stored.iter().any(|s| s.id == p.id)).cloned()) {
        let has_key = vf_llm::secrets::get(&p.id).ok().flatten().is_some_and(|k| !k.is_empty());
        let preset = presets.iter().any(|x| x.id == p.id);
        rows.push(ProviderRow { provider: p, has_key, preset });
    }
    Ok(rows)
}

#[tauri::command]
pub async fn provider_upsert(app: AppHandle, provider: Provider, api_key: Option<String>) -> Res<()> {
    let core = core::get(&app);
    core.store.upsert_provider(&provider)?;
    match api_key.as_deref().map(str::trim) {
        Some("") => vf_llm::secrets::delete(&provider.id)?,
        Some(k) => vf_llm::secrets::set(&provider.id, k)?,
        None => {}
    }
    Ok(())
}

#[tauri::command]
pub async fn provider_delete(app: AppHandle, id: ProviderId) -> Res<()> {
    let core = core::get(&app);
    core.store.delete_provider(&id)?;
    if let Err(e) = vf_llm::secrets::delete(&id) {
        log::warn!("deleting key for {}: {e:#}", id.0);
    }
    Ok(())
}

/// Round-trip latency in ms.
#[tauri::command]
pub async fn provider_test(app: AppHandle, id: ProviderId) -> Res<u64> {
    online()?;
    let core = core::get(&app);
    let p = core.provider(&id).ok_or_else(|| not_found("provider"))?;
    let s = core.settings();
    let model =
        if s.text.cleanup.provider.as_ref() == Some(&id) { s.text.cleanup.model.clone() } else { String::new() };
    let llm = vf_llm::generator(&p, &model)?;
    Ok(vf_llm::probe_latency(llm.as_ref()).await?)
}

#[tauri::command]
pub async fn provider_models(app: AppHandle, id: ProviderId) -> Res<Vec<String>> {
    online()?;
    let core = core::get(&app);
    let p = core.provider(&id).ok_or_else(|| not_found("provider"))?;
    Ok(vf_llm::list_models(&p).await?)
}

#[tauri::command]
pub async fn meeting_sources() -> Res<Vec<DeviceInfo>> {
    list_devices().await
}

#[tauri::command]
pub async fn meeting_start(app: AppHandle, mic: Option<DeviceKey>, loopback: Option<DeviceKey>) -> Res<RecordingId> {
    let core = core::get(&app);
    if lock(&core.meeting).is_some() {
        return Err(AppError::new("busy", "a meeting is already recording"));
    }
    if mic.is_none() && loopback.is_none() {
        return Err(AppError::new("invalid", "pick at least one source"));
    }
    let now = now_iso();
    let path = core.paths.recordings.join(format!("meeting-{}.wav", core::file_name_safe(&now)));
    let c = core.clone();
    let (m, l, p) = (mic.clone(), loopback.clone(), path.clone());
    let recorder = tauri::async_runtime::spawn_blocking(move || -> anyhow::Result<vf_meetings::Recorder> {
        let _ = &c;
        let mic = m.map(|k| core::open_source(DeviceKind::Mic, &k)).transpose()?;
        let lb = l.map(|k| core::open_source(DeviceKind::Loopback, &k)).transpose()?;
        vf_meetings::Recorder::start(mic, lb, &p, Arc::new(vf_meetings::MonotonicClock::default()))
    })
    .await
    .map_err(|e| anyhow::anyhow!("{e}"))??;
    let mut sources = Vec::new();
    if mic.is_some() {
        sources.push(DeviceKind::Mic);
    }
    if loopback.is_some() {
        sources.push(DeviceKind::Loopback);
    }
    let rec = Recording {
        id: RecordingId(0),
        title: None,
        audio_path: path,
        duration_ms: 0,
        channels: sources.len() as u8,
        sources,
        state: RecordingState::Recording,
        transcript: JobState::Idle,
        summary: JobState::Idle,
        summary_text: None,
        notes: None,
        created_at: now.clone(),
        updated_at: now,
        imported_from_v1: false,
    };
    let id = match core.store.insert_recording(&rec) {
        Ok(id) => id,
        Err(e) => {
            tauri::async_runtime::spawn_blocking(move || recorder.stop().ok()).await.ok();
            let _ = vf_core::remove_inside(&core.paths.data_dir, &rec.audio_path);
            return Err(e.into());
        }
    };
    *lock(&core.meeting) = Some(ActiveMeeting { id, recorder });
    crate::meetings::spawn_ticker(core.clone(), id);
    log::info!("meeting {} started", id.0);
    Ok(id)
}

fn set_meeting_state(core: &Core, state: RecordingState) -> Res<()> {
    let id = {
        let mut m = lock(&core.meeting);
        let a = m.as_mut().ok_or_else(|| AppError::new("idle", "no meeting is recording"))?;
        match state {
            RecordingState::Paused => a.recorder.pause()?,
            _ => a.recorder.resume()?,
        }
        a.id
    };
    if let Some(mut r) = core.store.recording(id)? {
        r.state = state;
        r.updated_at = now_iso();
        core.store.update_recording(&r)?;
    }
    Ok(())
}

#[tauri::command]
pub async fn meeting_pause(app: AppHandle) -> Res<()> {
    set_meeting_state(&core::get(&app), RecordingState::Paused)
}

#[tauri::command]
pub async fn meeting_resume(app: AppHandle) -> Res<()> {
    set_meeting_state(&core::get(&app), RecordingState::Recording)
}

#[tauri::command]
pub async fn meeting_stop(app: AppHandle) -> Res<Recording> {
    let core = core::get(&app);
    let active = lock(&core.meeting).take().ok_or_else(|| AppError::new("idle", "no meeting is recording"))?;
    Ok(crate::meetings::finish(&core, active).await?)
}

#[tauri::command]
pub async fn recordings_list(app: AppHandle) -> Res<Vec<Recording>> {
    Ok(core::get(&app).store.recordings()?)
}

#[tauri::command]
pub async fn recording_get(app: AppHandle, id: RecordingId) -> Res<RecordingDetail> {
    let core = core::get(&app);
    let recording = core.store.recording(id)?.ok_or_else(|| not_found("recording"))?;
    let segments = core.store.segments(id)?;
    Ok(RecordingDetail { recording, segments })
}

#[tauri::command]
pub async fn recording_update(
    app: AppHandle,
    id: RecordingId,
    title: Option<String>,
    notes: Option<String>,
) -> Res<Recording> {
    let core = core::get(&app);
    let mut r = core.store.recording(id)?.ok_or_else(|| not_found("recording"))?;
    r.title = title.filter(|t| !t.trim().is_empty());
    r.notes = notes.filter(|t| !t.trim().is_empty());
    r.updated_at = now_iso();
    core.store.update_recording(&r)?;
    Ok(r)
}

#[tauri::command]
pub async fn recording_delete(app: AppHandle, id: RecordingId) -> Res<()> {
    let core = core::get(&app);
    crate::meetings::discard(&core, Some(id)).await;
    core.jobs.cancel(id);
    core.store.delete_recording(id)?;
    vf_meetings::forget_pieces(&core.paths.recordings, id);
    Ok(())
}

#[tauri::command]
pub async fn recording_transcribe(app: AppHandle, id: RecordingId, model: Option<ModelId>) -> Res<()> {
    transcribe_impl(&core::get(&app), id, model).await
}

pub async fn transcribe_impl(core: &Arc<Core>, id: RecordingId, model: Option<ModelId>) -> Res<()> {
    let mut rec = core.store.recording(id)?.ok_or_else(|| not_found("recording"))?;
    let s = core.settings();
    let Some((model, model_path)) = core.on_disk(&model.unwrap_or(s.stt.model.clone()))? else {
        return Err(AppError::new("model_missing", "VoiceFlow needs the speech model first. Get it in Settings"));
    };
    if !rec.audio_path.is_file() {
        return Err(AppError::new("no_audio", "VoiceFlow can't find the audio file"));
    }
    let job = Job {
        id,
        kind: JobKind::Transcribe,
        audio_path: rec.audio_path.clone(),
        channels: rec.channels,
        opts: SttOptions { language: s.stt.language.clone(), word_timestamps: true, ..Default::default() },
        speech: Some(Speech { model, model_path, compute: s.stt.compute, pieces: core.paths.recordings.clone() }),
        transcript: None,
        summary_prompt: None,
        want_title: false,
    };
    let accepted = core.jobs.enqueue_with(job, || {
        rec.transcript = JobState::Queued;
        rec.updated_at = now_iso();
        core.store.update_recording(&rec)?;
        core.emit_job(id, JobKind::Transcribe, JobState::Queued);
        Ok::<(), AppError>(())
    })?;
    if !accepted {
        log::info!("recording {}: a transcription is already queued or running", id.0);
    }
    Ok(())
}

/// The service that writes summaries: the one an older version stored, or else the one that rewrites dictations.
fn summary_service(s: &Settings) -> Option<ProviderId> {
    s.meetings.summary_provider.clone().or_else(|| s.text.cleanup.provider.clone())
}

fn summary_model(s: &Settings, p: &Provider) -> String {
    if !s.meetings.summary_model.is_empty() {
        return s.meetings.summary_model.clone();
    }
    let rewriting = (s.text.cleanup.provider.as_ref() == Some(&p.id)).then(|| s.text.cleanup.model.clone());
    vf_llm::suggested_model(p, vf_llm::Purpose::Summary).or(rewriting).unwrap_or_default()
}

pub fn summarize_impl(core: &Arc<Core>, id: RecordingId) -> Res<()> {
    online()?;
    let mut rec = core.store.recording(id)?.ok_or_else(|| not_found("recording"))?;
    let segs = core.store.segments(id)?;
    if segs.is_empty() {
        return Err(AppError::new("no_transcript", "transcribe the recording first"));
    }
    let s = core.settings();
    let pid = summary_service(&s)
        .ok_or_else(|| AppError::new("no_provider", "Pick a service under Rewrite with AI in Settings first."))?;
    let p = core.provider(&pid).ok_or_else(|| not_found("provider"))?;
    let model = summary_model(&s, &p);
    let llm = vf_llm::generator(&p, &model)?;
    core.jobs.set_llm(Some(Arc::from(llm)));
    let transcript = segs.iter().map(|g| format!("{:?}: {}", g.speaker, g.text.trim())).collect::<Vec<_>>().join("\n");
    let job = Job {
        id,
        kind: JobKind::Summarize,
        audio_path: rec.audio_path.clone(),
        channels: rec.channels,
        opts: SttOptions { language: s.stt.language.clone(), ..Default::default() },
        speech: None,
        transcript: Some(transcript),
        summary_prompt: s.meetings.summary_prompt.clone(),
        want_title: s.meetings.auto_title && rec.title.is_none(),
    };
    let accepted = core.jobs.enqueue_with(job, || {
        rec.summary = JobState::Queued;
        rec.updated_at = now_iso();
        core.store.update_recording(&rec)?;
        core.emit_job(id, JobKind::Summarize, JobState::Queued);
        Ok::<(), AppError>(())
    })?;
    if !accepted {
        log::info!("recording {}: a summary is already queued or running", id.0);
    }
    Ok(())
}

#[tauri::command]
pub async fn recording_summarize(app: AppHandle, id: RecordingId) -> Res<()> {
    summarize_impl(&core::get(&app), id)
}

#[tauri::command]
pub async fn recording_cancel_job(app: AppHandle, id: RecordingId) -> Res<()> {
    let core = core::get(&app);
    if core.jobs.has(id) {
        core.jobs.cancel(id);
        return Ok(());
    }
    crate::meetings::forget_jobs(&core, id)
}

#[tauri::command]
pub async fn recording_export(app: AppHandle, id: RecordingId, format: ExportFormat) -> Res<PathBuf> {
    let core = core::get(&app);
    let rec = core.store.recording(id)?.ok_or_else(|| not_found("recording"))?;
    let segs = core.store.segments(id)?;
    let body = vf_meetings::export(&rec, &segs, format);
    let ext = match format {
        ExportFormat::Txt => "txt",
        ExportFormat::Md => "md",
        ExportFormat::Srt => "srt",
        ExportFormat::Json => "json",
    };
    let name = rec.title.as_deref().map(core::file_name_safe).unwrap_or_else(|| format!("recording-{}", id.0));
    let path = core.paths.exports.join(format!("{name}.{ext}"));
    core::ensure_parent(&path)?;
    std::fs::write(&path, body).map_err(|e| anyhow::anyhow!("writing {}: {e}", path.display()))?;
    Ok(path)
}

#[tauri::command]
pub async fn recording_import(app: AppHandle, path: PathBuf) -> Res<Recording> {
    let _work = crate::updates::file_work();
    let core = core::get(&app);
    let now = now_iso();
    let (dest, channels, duration_ms) = match vf_meetings::read_wav_info(&path) {
        Ok(info) if info.sample_rate == vf_core::SAMPLE_RATE => {
            let file =
                path.file_name().map(|f| f.to_string_lossy().into_owned()).unwrap_or_else(|| "import.wav".into());
            let dest = core.paths.recordings.join(format!("import-{}-{}", core::file_name_safe(&now), file));
            std::fs::copy(&path, &dest).map_err(|e| anyhow::anyhow!("copying {}: {e}", path.display()))?;
            (dest, info.channels.min(2) as u8, info.frames_on_disk() * 1000 / info.sample_rate.max(1) as u64)
        }
        _ => {
            let stem = path.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_else(|| "import".into());
            let dest = core.paths.recordings.join(format!(
                "import-{}-{}.wav",
                core::file_name_safe(&now),
                core::file_name_safe(&stem)
            ));
            let (src, out) = (path.clone(), dest.clone());
            let info = tokio::task::spawn_blocking(move || vf_audio::decode::decode_to_wav(&src, &out))
                .await
                .map_err(|e| anyhow::anyhow!("decode task: {e}"))??;
            (dest, info.channels as u8, info.duration_ms)
        }
    };
    let mut rec = Recording {
        id: RecordingId(0),
        title: path.file_stem().map(|s| s.to_string_lossy().into_owned()),
        audio_path: dest,
        duration_ms,
        channels,
        sources: if channels == 2 { vec![DeviceKind::Mic, DeviceKind::Loopback] } else { vec![DeviceKind::Mic] },
        state: RecordingState::Finished,
        transcript: JobState::Idle,
        summary: JobState::Idle,
        summary_text: None,
        notes: None,
        created_at: now.clone(),
        updated_at: now,
        imported_from_v1: false,
    };
    rec.id = core.store.insert_recording(&rec)?;
    Ok(rec)
}

#[tauri::command]
pub async fn open_dashboard(app: AppHandle, route: String) -> Res<()> {
    crate::windows::open_dashboard(&app, &route).map_err(|e| AppError::new("window", e.to_string()))
}

#[tauri::command]
pub async fn quit(app: AppHandle) -> Res<()> {
    app.exit(0);
    Ok(())
}

/// Fix-last: learn from the corrected text like a history edit, then copy it.
#[tauri::command]
pub async fn fix_last_apply(app: AppHandle, id: DictationId, fin: String) -> Res<Vec<Suggestion>> {
    let core = core::get(&app);
    let suggested = learn_edit(&core.store, id, &fin, EntrySource::FixLast)?;
    let mut o = core.settings().output;
    o.mode = vf_core::OutputMode::ClipboardOnly;
    o.prepend_space = false;
    core.output.deliver(&fin, None, &o).await?;
    Ok(suggested)
}

#[tauri::command]
pub async fn history_set_saved(app: AppHandle, id: DictationId, saved: bool) -> Res<()> {
    core::get(&app).store.set_saved(id, saved)?;
    Ok(())
}

/// How many dictations `retention` would delete now (starred rows are never counted).
#[tauri::command]
pub async fn history_retention_preview(app: AppHandle, retention: vf_core::Retention) -> Res<u32> {
    Ok(core::get(&app).store.retention_preview(retention, &now_iso())?)
}

/// Transcribes the take's saved audio again and returns the new after-rules text. A take that has no text (failed,
/// empty or cancelled) also keeps it, as `Kept(Retry)`; other takes are left as they are. Pastes nothing. Error codes:
/// `not_found`, `busy` (still running), `no_audio`, `no_speech`, `model_missing`.
#[tauri::command]
pub async fn history_retranscribe(app: AppHandle, id: DictationId, model: Option<ModelId>) -> Res<String> {
    use crate::take::Retry;
    let _work = crate::updates::file_work();
    crate::take::retry(&core::get(&app), id, model).await.map_err(|e| match e.downcast_ref() {
        Some(Retry::NotFound) => not_found("dictation"),
        Some(Retry::Running) => still_running(),
        Some(r @ Retry::NoAudio) => AppError::new("no_audio", r.to_string()),
        Some(r @ Retry::NoWords) => AppError::new("no_speech", r.to_string()),
        Some(r @ Retry::ModelMissing(_)) => AppError::new("model_missing", r.to_string()),
        None => e.into(),
    })
}

/// The dictation's saved WAV, if it still exists on disk.
#[tauri::command]
pub async fn history_audio(app: AppHandle, id: DictationId) -> Res<Option<PathBuf>> {
    Ok(core::get(&app).store.dictation_audio(id)?.filter(|p| p.is_file()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use vf_core::{AppId, Delivery, InjectMethod};

    #[test]
    fn fix_last_suggests_with_fix_last_source() {
        let store = vf_store::Store::open_in_memory().unwrap();
        let pasted = "I love my fellow Americans.";
        let id = store
            .insert_dictation(
                &DictationRecord {
                    id: None,
                    created_at: now_iso(),
                    app: Some(AppId("foot".into())),
                    raw: pasted.into(),
                    after_rules: pasted.into(),
                    after_llm: None,
                    pasted: pasted.into(),
                    fin: None,
                    edit_rate: None,
                    audio_ms: 1500,
                    stt_model: ModelId("test".into()),
                    llm_model: None,
                    t_stt_ms: 1,
                    t_tail_ms: 0,
                    t_rules_ms: 0,
                    t_llm_ms: None,
                    t_paste_ms: 1,
                    delivery: Delivery::Pasted { method: InjectMethod::VirtualKeyboard },
                    saved: false,
                    outcome: Some(vf_core::Outcome::Delivered),
                    ended_at: None,
                    has_audio: false,
                    pauses: Vec::new(),
                    sent_to: Default::default(),
                },
                None,
            )
            .unwrap();
        let fin = "I love my phellow Amerikans.";
        let suggested = learn_edit(&store, id, fin, EntrySource::FixLast).unwrap();
        assert_eq!(
            suggested.iter().map(|s| (s.heard.as_str(), s.term.as_str())).collect::<Vec<_>>(),
            [("fellow Americans", "phellow Amerikans")]
        );
        assert_eq!(store.dictionary().unwrap()[0].source, EntrySource::FixLast);

        let corrections = store.corrections(10).unwrap();
        assert_eq!(corrections.len(), 1);
        assert_eq!(corrections[0].via, EntrySource::FixLast);
        assert_eq!(corrections[0].dictation, id);
        assert_eq!(corrections[0].fin, fin);

        let rules = store.rules().unwrap();
        assert!(
            rules.iter().any(|r| r.pattern == "fellow Americans"
                && r.replace == "phellow Amerikans"
                && r.status == EntryStatus::Candidate),
            "{rules:?}"
        );
        assert_eq!(store.dictation(id).unwrap().unwrap().fin.as_deref(), Some(fin));
    }

    /// Settings has no control for summaries: they use the service that rewrites dictations, unless one was stored.
    #[test]
    fn summaries_use_the_rewriting_service_unless_an_older_version_stored_one() {
        let service = |id: &str| vf_llm::presets().into_iter().find(|p| p.id.0 == id).unwrap();
        let mut s = Settings::default();
        assert_eq!(summary_service(&s), None);
        s.text.cleanup.provider = Some(ProviderId("ollama".into()));
        s.text.cleanup.model = "qwen3:4b".into();
        assert_eq!(summary_service(&s), Some(ProviderId("ollama".into())));
        assert_eq!(summary_model(&s, &service("ollama")), "qwen3:4b");
        s.meetings.summary_provider = Some(ProviderId("openai".into()));
        assert_eq!(summary_service(&s), Some(ProviderId("openai".into())));
        assert_eq!(summary_model(&s, &service("openai")), "", "another service's model is not borrowed");
        s.meetings.summary_model = "gpt-5".into();
        assert_eq!(summary_model(&s, &service("openai")), "gpt-5");
    }
}
