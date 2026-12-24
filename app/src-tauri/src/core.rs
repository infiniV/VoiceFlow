use crate::events::{CapabilitiesEvent, JobEvent, MeetingEvent, ModelEvent};
use anyhow::Context;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, RwLock};
use std::time::Instant;
use tauri::{AppHandle, Manager};
use tauri_specta::Event;
use tokio::sync::mpsc;
use vf_core::{
    Capabilities, CaptureSource, CheckRow, CheckState, ComputePref, DeviceKind, Fix, Input, JobKind, JobState,
    MeetingSegment, ModelId, ModelSpec, ModelStatus, Paths, Provider, ProviderId, Recording, RecordingId,
    RecordingState, Settings, Speaker, SpeechEngine,
};
use vf_meetings::{JobOutput, JobQueue, JobUpdate, Recorder};
use vf_store::Store;
use vf_stt::{Downloader, Supervisor};

static STARTED: OnceLock<Instant> = OnceLock::new();
static HEADLESS: AtomicBool = AtomicBool::new(false);

/// `voiceflow --headless` (e2e builds): set by `main` before `run`.
pub fn set_headless() {
    HEADLESS.store(true, Ordering::Relaxed);
}

/// Headless agent mode: no tray, windows, hotkeys, mic, cues, media pause, focus or selection reads, `.desktop` or
/// autostart writes; delivery goes to the e2e sink file. Always false without the `e2e` feature.
pub fn headless() -> bool {
    cfg!(feature = "e2e") && HEADLESS.load(Ordering::Relaxed)
}

/// The focused app for per-app overrides; `None` headless, where the operator's focus is none of our business.
pub fn focused_app() -> Option<vf_core::AppId> {
    if headless() { None } else { vf_output::focused_app() }
}

/// Marks process start; `main` calls it first so `tray-ready` can report cold start.
pub fn mark_start() {
    STARTED.get_or_init(Instant::now);
}

pub fn since_start_ms() -> u128 {
    STARTED.get().map(|i| i.elapsed().as_millis()).unwrap_or(0)
}

/// `VOICEFLOW_DATA_DIR`, else the platform data dir + `VoiceFlow` (CONTRACTS §2).
pub fn data_dir() -> PathBuf {
    match std::env::var_os("VOICEFLOW_DATA_DIR").filter(|v| !v.is_empty()) {
        Some(d) => PathBuf::from(d),
        None => dirs::data_local_dir().unwrap_or_else(std::env::temp_dir).join("VoiceFlow"),
    }
}

/// UTC RFC 3339 with millisecond precision.
pub fn now_iso() -> String {
    let now = time::OffsetDateTime::now_utc();
    let fmt = time::macros::format_description!("[year]-[month]-[day]T[hour]:[minute]:[second].[subsecond digits:3]Z");
    now.format(&fmt).unwrap_or_default()
}

pub struct ActiveMeeting {
    pub id: RecordingId,
    pub recorder: Recorder,
}

pub struct Core {
    pub app: AppHandle,
    pub paths: Paths,
    pub store: Arc<Store>,
    settings: RwLock<Settings>,
    pub caps: Capabilities,
    pub stt: Arc<Supervisor>,
    pub meet_stt: Arc<Supervisor>,
    pub downloader: Arc<Downloader>,
    pub output: vf_output::Output,
    pub inputs: mpsc::UnboundedSender<Input>,
    pub mic: Mutex<Option<vf_audio::MicSource>>,
    pub mic_test: Mutex<bool>,
    pub hotkeys: tokio::sync::Mutex<Option<vf_input::HotkeyHandle>>,
    pub hotkey_error: Mutex<Option<String>>,
    pub hold_down: Arc<AtomicBool>,
    /// Set by the language hold key; the next session takes `stt.alt_language` and clears it.
    pub lang_override: Arc<AtomicBool>,
    /// Set by the command chord; the next session reads the selection and rewrites it (F9).
    pub command_next: Arc<AtomicBool>,
    pub meeting: Mutex<Option<ActiveMeeting>>,
    pub jobs: JobQueue,
    /// `e2e`: the WAV the next session reads instead of the mic.
    pub pending_audio: Mutex<Option<PathBuf>>,
}

pub fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

pub fn get(app: &AppHandle) -> Arc<Core> {
    app.state::<Arc<Core>>().inner().clone()
}

impl Core {
    pub fn settings(&self) -> Settings {
        self.settings.read().unwrap_or_else(|e| e.into_inner()).clone()
    }

    pub fn put_settings(&self, s: Settings) -> anyhow::Result<()> {
        self.store.save_settings(&s)?;
        *self.settings.write().unwrap_or_else(|e| e.into_inner()) = s;
        Ok(())
    }

    pub fn send(&self, input: Input) {
        let _ = self.inputs.send(input);
    }

    pub fn models(&self) -> Vec<ModelSpec> {
        let mut all: Vec<ModelSpec> =
            vf_stt::catalog::catalog().into_iter().filter(|m| m.family != vf_core::ModelFamily::Vad).collect();
        all.extend(vf_stt::imported_models(&self.paths.models));
        all
    }

    pub fn model(&self, id: &ModelId) -> Option<ModelSpec> {
        self.models().into_iter().find(|m| &m.id == id)
    }

    /// Loads `id` into `engine` if it is on disk. Returns false when the model is missing.
    pub async fn load_model(&self, engine: &Supervisor, id: &ModelId, compute: ComputePref) -> anyhow::Result<bool> {
        let spec = self.model(id).with_context(|| format!("unknown model {}", id.0))?;
        if !matches!(self.downloader.status(&spec), ModelStatus::Ready) {
            log::warn!("model {} is not downloaded; not loading", id.0);
            ModelEvent { id: id.clone(), status: ModelStatus::Missing }.emit(&self.app).ok();
            return Ok(false);
        }
        if engine.info().is_some_and(|i| &i.model == id) {
            return Ok(true);
        }
        let path = self.downloader.path(&spec);
        let info = engine.load(&spec, &path, compute).await?;
        log::info!("stt model loaded: {} on {} in {} ms", info.model.0, info.backend, info.load_ms);
        Ok(true)
    }

    pub fn provider(&self, id: &ProviderId) -> Option<Provider> {
        let stored = self.store.providers().unwrap_or_default();
        stored.into_iter().chain(vf_llm::presets()).find(|p| &p.id == id)
    }

    pub fn report(&self) -> vf_core::CapabilityReport {
        let settings = self.settings();
        // Lazily, here rather than in probe(): one read-only `hyprctl binds -j` (capped at 500 ms) tells whether the
        // user added the portal hold bind, which no portal call reports.
        let hold = match &self.caps.session {
            vf_core::Session::Wayland { compositor: vf_core::Compositor::Hyprland }
                if self.caps.hotkey.contains(&vf_core::HotkeyMethod::Portal) =>
            {
                vf_platform::hypr_binds::query()
            }
            _ => None,
        };
        let mut report = vf_platform::report_with_binds(&self.caps, &settings, hold);
        if let Some(why) = lock(&self.hotkey_error).clone() {
            let fix = match &self.caps.session {
                vf_core::Session::Wayland { compositor } => std::env::current_exe().ok().and_then(|exe| {
                    vf_input::compositor_snippet(compositor, &settings.hotkeys, &exe)
                        .map(|text| Fix::Snippet { label: "Compositor binds".into(), text })
                }),
                _ => None,
            };
            report.rows.push(CheckRow {
                capability: "hotkeys".into(),
                method: None,
                state: CheckState::Missing,
                why: format!("No hotkey backend started: {why}"),
                fix,
            });
        }
        report
    }

    pub fn label_segments(rec: &Recording, mut segs: Vec<MeetingSegment>) -> Vec<MeetingSegment> {
        if rec.channels == 1 {
            let who = match rec.sources.as_slice() {
                [DeviceKind::Mic] => Speaker::Me,
                [DeviceKind::Loopback] => Speaker::Them,
                _ => Speaker::Unknown,
            };
            for s in &mut segs {
                if s.speaker == Speaker::Unknown {
                    s.speaker = who;
                }
            }
        }
        segs
    }

    pub fn emit_job(&self, id: RecordingId, kind: JobKind, state: JobState) {
        JobEvent { id, kind, state }.emit(&self.app).ok();
    }
}

pub fn start(app: &AppHandle) -> anyhow::Result<Arc<Core>> {
    let paths = Paths::under(data_dir());
    for d in [&paths.models, &paths.recordings, &paths.audio, &paths.exports, &paths.logs] {
        std::fs::create_dir_all(d).with_context(|| format!("creating {}", d.display()))?;
    }
    #[cfg(feature = "e2e")]
    vf_llm::secrets::install(Arc::new(vf_llm::secrets::FileStore::new(paths.data_dir.join("secrets.json"))));

    let caps = vf_platform::probe();
    log::info!("probe: {caps:?}");
    let store = Arc::new(Store::open(&paths.db)?);
    // Headless never reads ~/.VoiceFlow or the keyring the v1 import copies from.
    if !headless() {
        import_v1(&store);
    }
    let settings = store.settings().unwrap_or_else(|e| {
        log::error!("stored settings unreadable, using defaults: {e:#}");
        Settings::default()
    });

    let exe = std::env::current_exe().context("current exe")?;
    let stt = Arc::new(Supervisor::new(exe.clone()));
    let meet_stt = Arc::new(Supervisor::new(exe));
    let downloader = Arc::new(Downloader::new(paths.models.clone()));
    let hold_down = Arc::new(AtomicBool::new(false));
    let probe_flag = hold_down.clone();
    let output = output_for(&caps).with_modifier_probe(Arc::new(move || probe_flag.load(Ordering::Relaxed)));

    let (job_tx, job_rx) = mpsc::channel::<JobUpdate>(64);
    let jobs = JobQueue::new(meet_stt.clone() as Arc<dyn SpeechEngine>, None, job_tx);
    let (inputs, input_rx) = mpsc::unbounded_channel();

    let core = Arc::new(Core {
        app: app.clone(),
        paths,
        store,
        settings: RwLock::new(settings.clone()),
        caps,
        stt,
        meet_stt,
        downloader,
        output,
        inputs,
        mic: Mutex::new(None),
        mic_test: Mutex::new(false),
        hotkeys: tokio::sync::Mutex::new(None),
        hotkey_error: Mutex::new(None),
        hold_down,
        lang_override: Arc::new(AtomicBool::new(false)),
        command_next: Arc::new(AtomicBool::new(false)),
        meeting: Mutex::new(None),
        jobs,
        pending_audio: Mutex::new(None),
    });
    app.manage(core.clone());
    recover_recordings(&core);
    crate::history_audio::sweep(&core);
    crate::runtime::spawn(core.clone(), input_rx);
    spawn_job_updates(core.clone(), job_rx);
    spawn_partials(core.clone());
    crate::idle::spawn_reaper(core.clone());

    {
        let core = core.clone();
        tauri::async_runtime::spawn(async move {
            let s = core.settings();
            if let Err(e) = core.load_model(&core.stt, &s.stt.model, s.stt.compute).await {
                log::error!("loading {}: {e:#}", s.stt.model.0);
            }
        });
    }
    if headless() {
        log::info!("headless: no mic, hotkeys or .desktop file");
        return Ok(core);
    }
    {
        let core = core.clone();
        tauri::async_runtime::spawn_blocking(move || reopen_mic(&core));
    }
    {
        let core = core.clone();
        tauri::async_runtime::spawn(async move { start_hotkeys(core).await });
    }
    Ok(core)
}

#[cfg(feature = "e2e")]
fn output_for(caps: &Capabilities) -> vf_output::Output {
    if headless() {
        let sink = crate::e2e::E2eDir::current().sink();
        log::info!("headless: delivering to {}", sink.display());
        return vf_output::Output::file_sink(&sink);
    }
    vf_output::Output::new(caps)
}

#[cfg(not(feature = "e2e"))]
fn output_for(caps: &Capabilities) -> vf_output::Output {
    vf_output::Output::new(caps)
}

fn import_v1(store: &Store) {
    let v1 = match std::env::var_os("VOICEFLOW_V1_DB") {
        Some(p) => PathBuf::from(p),
        None => match dirs::home_dir() {
            Some(h) => h.join(".VoiceFlow").join("VoiceFlow.db"),
            None => return,
        },
    };
    if !v1.is_file() || store.meta("migrated_from_v1").ok().flatten().is_some() {
        return;
    }
    match store.import_v1(&v1) {
        Ok(report) => {
            log::info!(
                "v1 import: {} dictations, {} recordings, {} segments, settings {}",
                report.dictations,
                report.recordings,
                report.segments,
                report.settings
            );
            for (preset, id) in report.keyring {
                match vf_llm::secrets::migrate_v1(&preset, &id) {
                    Ok(true) => log::info!("v1 key for {preset} copied to provider:{}", id.0),
                    Ok(false) => {}
                    Err(e) => log::warn!("v1 key for {preset}: {e:#}"),
                }
            }
        }
        Err(e) => log::error!("v1 import failed: {e:#}"),
    }
}

fn recover_recordings(core: &Core) {
    let rows = core.store.recordings().unwrap_or_default();
    let stale: Vec<Recording> =
        rows.into_iter().filter(|r| matches!(r.state, RecordingState::Recording | RecordingState::Paused)).collect();
    if stale.is_empty() {
        return;
    }
    let fixed = vf_meetings::recover(&core.paths.recordings, &stale);
    for mut r in stale {
        match fixed.iter().find(|f| f.id == r.id) {
            Some(f) => {
                r.duration_ms = f.duration_ms;
                r.channels = f.channels;
                r.state = RecordingState::Recovered;
            }
            None => {
                r.state = RecordingState::Finished;
                r.transcript = JobState::Failed { error: "audio file missing after a crash".into() };
            }
        }
        r.updated_at = now_iso();
        if let Err(e) = core.store.update_recording(&r) {
            log::error!("recovering recording {}: {e:#}", r.id.0);
        }
    }
}

/// Reopens the mic on the configured device. A running mic test moves to the new device.
pub fn reopen_mic(core: &Arc<Core>) {
    if headless() {
        return;
    }
    let key = core.settings().audio.input;
    let testing = *lock(&core.mic_test);
    let mut slot = lock(&core.mic);
    *slot = None;
    match vf_audio::MicSource::open(key.as_ref()) {
        Ok(mut m) => {
            if testing && let Err(e) = crate::commands::start_level_meter(core, &mut m) {
                log::error!("mic test on the new device: {e:#}");
            }
            *slot = Some(m);
        }
        Err(e) => log::error!("mic unavailable: {e:#}"),
    }
}

#[cfg(target_os = "linux")]
fn ensure_desktop_file() {
    let Some(dir) = dirs::data_dir().map(|d| d.join("applications")) else { return };
    let path = dir.join(format!("{}.desktop", vf_input::APP_ID));
    if path.exists() {
        return;
    }
    let Ok(exe) = std::env::current_exe() else { return };
    let body = format!(
        "[Desktop Entry]\nType=Application\nName=VoiceFlow\nComment=Voice to text\nExec={}\nIcon=voiceflow\n\
         Terminal=false\nCategories=Utility;Accessibility;\nNoDisplay=true\n",
        exe.display()
    );
    match std::fs::create_dir_all(&dir).and_then(|_| std::fs::write(&path, body)) {
        Ok(()) => log::info!("installed {}", path.display()),
        Err(e) => log::warn!("could not install {}: {e}", path.display()),
    }
}

async fn start_hotkeys(core: Arc<Core>) {
    #[cfg(target_os = "linux")]
    ensure_desktop_file();
    let s = core.settings();
    let (tx, mut rx) = mpsc::channel(32);
    match vf_input::start(&core.caps, &s.hotkeys.method, &s.hotkeys, tx).await {
        Ok(h) => {
            log::info!("hotkeys ready: {:?} {:?}", h.method(), h.triggers());
            *core.hotkeys.lock().await = Some(h);
            *lock(&core.hotkey_error) = None;
        }
        Err(e) => {
            log::warn!("hotkeys unavailable, continuing without them: {e:#}");
            *lock(&core.hotkey_error) = Some(format!("{e:#}"));
        }
    }
    CapabilitiesEvent(core.report()).emit(&core.app).ok();
    let mut command_held = false;
    while let Some(ev) = rx.recv().await {
        use vf_input::{Action, HotkeyEvent};
        match ev {
            HotkeyEvent::Pressed(Action::Hold) => {
                core.hold_down.store(true, Ordering::Relaxed);
                core.send(Input::HoldDown);
            }
            HotkeyEvent::Released(Action::Hold) => {
                core.hold_down.store(false, Ordering::Relaxed);
                core.send(Input::HoldUp);
            }
            HotkeyEvent::Pressed(Action::LanguageHold) => {
                // Only a press that can start a session arms the override.
                if !core.hold_down.swap(true, Ordering::Relaxed) {
                    core.lang_override.store(true, Ordering::Relaxed);
                }
                core.send(Input::HoldDown);
            }
            HotkeyEvent::Released(Action::LanguageHold) => {
                core.hold_down.store(false, Ordering::Relaxed);
                core.send(Input::HoldUp);
            }
            HotkeyEvent::Pressed(Action::Toggle) => core.send(Input::TogglePress),
            HotkeyEvent::Pressed(Action::PasteLast) => {
                if let Err(e) = crate::commands::paste_last_impl(&core).await {
                    log::warn!("paste last: {}", e.message);
                }
            }
            HotkeyEvent::Pressed(Action::FixLast) => crate::windows::open_fix_last(&core.app),
            HotkeyEvent::Pressed(Action::Command) => {
                if !core.hold_down.load(Ordering::Relaxed) {
                    command_held = true;
                    core.command_next.store(true, Ordering::Relaxed);
                    core.hold_down.store(true, Ordering::Relaxed);
                    core.send(Input::HoldDown);
                }
            }
            HotkeyEvent::Released(Action::Command) if command_held => {
                command_held = false;
                // A press the reducer ignored (busy) must not turn the next dictation into a command.
                core.command_next.store(false, Ordering::Relaxed);
                core.hold_down.store(false, Ordering::Relaxed);
                core.send(Input::HoldUp);
            }
            HotkeyEvent::Released(_) => {}
        }
    }
}

fn spawn_partials(core: Arc<Core>) {
    let mut rx = core.stt.partials();
    tauri::async_runtime::spawn(async move {
        loop {
            match rx.recv().await {
                Ok((_, text)) => {
                    crate::events::PartialEvent { text }.emit(&core.app).ok();
                }
                Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => {}
                Err(_) => return,
            }
        }
    });
}

fn spawn_job_updates(core: Arc<Core>, mut rx: mpsc::Receiver<JobUpdate>) {
    tauri::async_runtime::spawn(async move {
        while let Some(u) = rx.recv().await {
            if let Err(e) = apply_job_update(&core, u) {
                log::error!("job update: {e:#}");
            }
        }
    });
}

fn apply_job_update(core: &Arc<Core>, u: JobUpdate) -> anyhow::Result<()> {
    let Some(mut rec) = core.store.recording(u.id)? else { return Ok(()) };
    match u.kind {
        JobKind::Transcribe => rec.transcript = u.state.clone(),
        JobKind::Summarize => rec.summary = u.state.clone(),
    }
    let mut then_summarize = false;
    match u.output {
        Some(JobOutput::Transcript(segs)) => {
            let segs = Core::label_segments(&rec, segs);
            log::info!("recording {} transcribed: {} segments", rec.id.0, segs.len());
            core.store.set_segments(rec.id, &segs)?;
            let s = core.settings();
            then_summarize = s.meetings.auto_summarize && s.meetings.summary_provider.is_some();
        }
        Some(JobOutput::Summary { text, title }) => {
            rec.summary_text = Some(text);
            if rec.title.is_none() {
                rec.title = title;
            }
        }
        None => {}
    }
    rec.updated_at = now_iso();
    core.store.update_recording(&rec)?;
    let terminal = matches!(u.state, JobState::Done | JobState::Failed { .. } | JobState::Idle);
    core.emit_job(u.id, u.kind, u.state);
    if terminal && core.jobs.is_idle() {
        let stt = core.meet_stt.clone();
        tauri::async_runtime::spawn(async move { stt.unload().await });
    }
    if then_summarize {
        let core = core.clone();
        tauri::async_runtime::spawn(async move {
            if let Err(e) = crate::commands::summarize_impl(&core, u.id) {
                log::warn!("auto summarize: {}", e.message);
            }
        });
    }
    Ok(())
}

/// Emits `MeetingEvent` at 10 Hz while `id` is the active recording.
pub fn spawn_meeting_ticker(core: Arc<Core>, id: RecordingId) {
    tauri::async_runtime::spawn(async move {
        let mut tick = tokio::time::interval(std::time::Duration::from_millis(100));
        loop {
            tick.tick().await;
            let ev = {
                let m = lock(&core.meeting);
                match m.as_ref() {
                    Some(a) if a.id == id => {
                        let (l, r) = a.recorder.levels();
                        MeetingEvent {
                            id,
                            state: a.recorder.state(),
                            elapsed_ms: a.recorder.elapsed_ms(),
                            level_l: l,
                            level_r: r,
                        }
                    }
                    _ => return,
                }
            };
            ev.emit(&core.app).ok();
        }
    });
}

pub fn open_source(kind: DeviceKind, key: &vf_core::DeviceKey) -> anyhow::Result<Box<dyn CaptureSource>> {
    #[cfg(feature = "e2e")]
    if let Some(path) = crate::e2e::source::file_key(key) {
        return Ok(Box::new(crate::e2e::source::FileSource::open(kind, &path)?));
    }
    let key = Some(key).filter(|k| !k.0.is_empty() && k.0 != "default");
    Ok(match kind {
        DeviceKind::Mic => Box::new(vf_audio::MicSource::open(key)?),
        DeviceKind::Loopback => Box::new(vf_audio::LoopbackSource::open(key)?),
    })
}

pub fn file_name_safe(s: &str) -> String {
    s.chars().map(|c| if c.is_alphanumeric() || c == '-' { c } else { '_' }).take(60).collect()
}

pub fn ensure_parent(p: &Path) -> anyhow::Result<()> {
    if let Some(d) = p.parent() {
        std::fs::create_dir_all(d)?;
    }
    Ok(())
}
