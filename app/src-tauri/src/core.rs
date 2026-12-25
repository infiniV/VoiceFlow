use crate::events::{CapabilitiesEvent, JobEvent, ModelEvent};
use crate::take::{self, Msg};
use anyhow::Context;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, RwLock};
use std::time::Instant;
use tauri::{AppHandle, Manager};
use tauri_specta::Event;
use tokio::sync::mpsc;
use vf_core::{
    Capabilities, CaptureSource, CheckRow, CheckState, ComputePref, DeviceKind, Fix, JobKind, JobState, MeetingSegment,
    ModelId, ModelSpec, ModelStatus, Paths, Profile, Provider, ProviderId, Recording, RecordingId, RecordingState,
    Settings, Speaker, SpeechEngine, TalkKey,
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

/// Headless agent mode: no tray, windows, hotkeys, mic, cues, focus reads, `.desktop` or
/// autostart writes; delivery goes to the e2e sink file. Always false without the `e2e` feature.
pub fn headless() -> bool {
    cfg!(feature = "e2e") && HEADLESS.load(Ordering::Relaxed)
}

/// Marks process start; `main` calls it first so `tray-ready` can report cold start.
pub fn mark_start() {
    STARTED.get_or_init(Instant::now);
}

pub fn since_start_ms() -> u128 {
    STARTED.get().map(|i| i.elapsed().as_millis()).unwrap_or(0)
}

/// This profile's data folder (CONTRACTS §2).
pub fn data_dir() -> PathBuf {
    Profile::current().data_dir.clone()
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
    /// The user's history could not be opened, and `store` holds this run's only.
    pub stand_in: AtomicBool,
    /// What this start has to tell the user, one sentence each.
    pub notices: Mutex<Vec<String>>,
    settings: RwLock<Settings>,
    /// As found at the start. `caps_now` has what can change since.
    pub caps: Capabilities,
    pub stt: Arc<Supervisor>,
    /// Held by the take that feeds the speech worker, and by whoever changes its model or processor: a change waits for
    /// the take.
    pub live_turn: tokio::sync::Mutex<()>,
    pub downloader: Arc<Downloader>,
    pub output: vf_output::Output,
    pub inputs: mpsc::UnboundedSender<Msg>,
    pub mics: vf_audio::Mics,
    /// The microphone test that is on.
    pub mic_test: Mutex<Option<u64>>,
    pub hotkeys: tokio::sync::Mutex<Option<vf_input::HotkeyHandle>>,
    pub hotkey_error: Mutex<Option<String>>,
    pub hands: Arc<vf_input::Hands>,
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
        self.use_settings(s);
        Ok(())
    }

    /// Goes on with `s` without saving it.
    pub fn use_settings(&self, s: Settings) {
        vf_net::set_offline(s.general.offline);
        *self.settings.write().unwrap_or_else(|e| e.into_inner()) = s;
    }

    pub fn send(&self, msg: impl Into<Msg>) {
        let _ = self.inputs.send(msg.into());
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

    /// A model and its file. `None` when it is not downloaded, and the pages are told.
    pub fn on_disk(&self, id: &ModelId) -> anyhow::Result<Option<(ModelSpec, PathBuf)>> {
        let spec = self.model(id).with_context(|| format!("unknown model {}", id.0))?;
        if !matches!(self.downloader.status(&spec), ModelStatus::Ready) {
            log::warn!("model {} is not downloaded; not loading", id.0);
            ModelEvent { id: id.clone(), status: ModelStatus::Missing }.emit(&self.app).ok();
            return Ok(None);
        }
        let path = self.downloader.path(&spec);
        Ok(Some((spec, path)))
    }

    /// Makes `id` the model for dictation and loads it, for the holder of `live_turn`. False when it is missing.
    pub async fn load_model(&self, id: &ModelId, compute: ComputePref) -> anyhow::Result<bool> {
        let Some((spec, path)) = self.on_disk(id)? else { return Ok(false) };
        let before = self.stt.info();
        let info = self.stt.load(&spec, &path, compute).await?;
        if before.as_ref() != Some(&info) {
            log::info!("stt model loaded: {} on {} in {} ms", info.model.0, info.backend, info.load_ms);
            // The pages show which processor it runs on.
            ModelEvent { id: id.clone(), status: ModelStatus::Ready }.emit(&self.app).ok();
        }
        Ok(true)
    }

    /// Loads the model that is chosen in the settings, after the take that is being recorded.
    pub async fn load_chosen_model(&self) -> anyhow::Result<bool> {
        let _turn = self.live_turn.lock().await;
        let stt = self.settings().stt;
        self.load_model(&stt.model, stt.compute).await.with_context(|| format!("loading {}", stt.model.0))
    }

    pub fn provider(&self, id: &ProviderId) -> Option<Provider> {
        let stored = self.store.providers().unwrap_or_default();
        stored.into_iter().chain(vf_llm::presets()).find(|p| &p.id == id)
    }

    pub fn caps_now(&self) -> Capabilities {
        vf_platform::permission::now(&self.caps)
    }

    pub fn report(&self) -> vf_core::CapabilityReport {
        let settings = self.settings();
        let caps = crate::windows::shown_caps(self);
        // Lazily, here rather than in probe(): one read-only `hyprctl binds -j` (capped at 500 ms) tells whether the
        // user added the portal hold bind, which no portal call reports.
        let hyprland = vf_core::Session::Wayland { compositor: vf_core::Compositor::Hyprland };
        let binds = (self.caps.session == hyprland).then(vf_platform::hypr_binds::query).flatten();
        // Busy only for the moment the keys are being changed.
        let reach = self.hotkeys.try_lock().ok().and_then(|h| h.as_ref().map(|h| h.reach())).unwrap_or_default();
        let paste = Some(vf_platform::PasteNow::new(self.output.may_paste()));
        let live = vf_platform::Live { binds, reach, paste };
        let mut report = vf_platform::report_live(&caps, &settings, &live);
        // Without the permission the key's own error only repeats what the row already says.
        if !vf_platform::waits_for_permission(&caps)
            && let Some(why) = lock(&self.hotkey_error).clone()
        {
            let fix = match &self.caps.session {
                vf_core::Session::Wayland { compositor } => std::env::current_exe().ok().and_then(|exe| {
                    vf_input::compositor_snippet(compositor, &settings.hotkeys, &exe).map(|text| Fix::Snippet {
                        label: "Connect the key in your desktop's settings file".into(),
                        text,
                    })
                }),
                _ => None,
            };
            // One row for the key: what went wrong replaces what should have worked.
            let failed = CheckRow {
                capability: "hotkey".into(),
                method: None,
                state: CheckState::Missing,
                why: format!("VoiceFlow can't hear your key here. Reason: {why}"),
                fix,
            };
            report.rows.retain(|r| r.capability != failed.capability);
            report.rows.insert(0, failed);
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

pub fn make_folders(paths: &Paths) {
    for d in [&paths.models, &paths.recordings, &paths.audio, &paths.takes, &paths.exports, &paths.logs] {
        if let Err(e) = std::fs::create_dir_all(d) {
            log::error!("creating {}: {e}", d.display());
        }
    }
}

pub fn start(app: &AppHandle) -> anyhow::Result<Arc<Core>> {
    let profile = Profile::current();
    let paths = profile.paths();
    let (store, trouble) = vf_store::open_for_app(&paths.db)?;
    make_folders(&paths);
    #[cfg(feature = "e2e")]
    vf_llm::secrets::install(Arc::new(vf_llm::secrets::FileStore::new(paths.data_dir.join("secrets.json"))));

    #[cfg(feature = "e2e")]
    let caps = crate::e2e::pretended().unwrap_or_else(vf_platform::probe);
    #[cfg(not(feature = "e2e"))]
    let caps = vf_platform::probe();
    log::info!("probe: {caps:?}");
    let (settings, lost) = store.load_settings().unwrap_or_else(|e| {
        log::error!("no settings, using defaults: {e:#}");
        (Settings::default(), vec![String::new()])
    });
    // Before anything can want the network.
    vf_net::set_offline(settings.general.offline);
    let notices = crate::notices::at_start(profile, &store, trouble.as_ref(), &lost);
    for n in &notices {
        log::warn!("notice: {n}");
    }
    let stand_in = trouble.is_some_and(|t| t.stand_in());
    let store = Arc::new(store);

    let exe = std::env::current_exe().context("current exe")?;
    let stt = Arc::new(Supervisor::new(exe, tauri::async_runtime::handle().inner().clone()));
    let downloader = Arc::new(Downloader::new(paths.models.clone()));
    let hands = Arc::new(vf_input::Hands::default());
    let on_keys = hands.clone();
    let permission = Arc::new(PastePermission { store: store.clone(), app: app.clone() });
    let own_keys = hands.clone();
    let output = output_for(&caps, permission)
        .with_modifier_probe(Arc::new(move || on_keys.on_keys(Instant::now())))
        .with_keys_notice(Arc::new(move |chord| own_keys.pasting(chord, Instant::now())));

    let (job_tx, job_rx) = mpsc::channel::<JobUpdate>(64);
    let jobs = JobQueue::new(stt.clone() as Arc<dyn SpeechEngine>, None, job_tx);
    let (inputs, input_rx) = mpsc::unbounded_channel();

    let mics = take::mics(&store);
    let core = Arc::new(Core {
        app: app.clone(),
        paths,
        store,
        stand_in: AtomicBool::new(stand_in),
        notices: Mutex::new(notices),
        settings: RwLock::new(settings.clone()),
        caps,
        stt,
        live_turn: Default::default(),
        downloader,
        output,
        inputs,
        mics,
        mic_test: Mutex::new(None),
        hotkeys: tokio::sync::Mutex::new(None),
        hotkey_error: Mutex::new(None),
        hands,
        meeting: Mutex::new(None),
        jobs,
        pending_audio: Mutex::new(None),
    });
    app.manage(core.clone());
    let repaired = recover_recordings(&core, |_| true);
    // It goes by the audio files, and in a stand-in none of them has its row.
    let lost = if stand_in { Vec::new() } else { take::recover::unfinished(&core) };
    take::spawn(core.clone(), input_rx);
    take::recover::recover(&core, lost);
    take::recover::sweep(&core);
    spawn_job_updates(core.clone(), job_rx);
    spawn_partials(core.clone());

    {
        let core = core.clone();
        tauri::async_runtime::spawn(async move {
            if let Err(e) = core.load_chosen_model().await {
                log::error!("{e:#}");
            }
            // After the model for dictation, which someone may be waiting for.
            if let Err(e) = crate::meetings::resume(&core, &repaired) {
                log::error!("resuming transcripts: {e:#}");
            }
            take::recover::write_waiting(&core).await;
        });
    }
    if headless() {
        log::info!("headless: no mic, hotkeys or .desktop file");
        #[cfg(feature = "e2e")]
        crate::e2e::keys::start(&core);
        return Ok(core);
    }
    {
        let core = core.clone();
        tauri::async_runtime::spawn_blocking(move || {
            reopen_mic(&core);
            core.mics.follow();
        });
    }
    {
        let core = core.clone();
        tauri::async_runtime::spawn(async move { start_hotkeys(core).await });
    }
    if let Some(allowed) = vf_platform::permission::allowed() {
        tauri::async_runtime::spawn(follow_permission(core.clone(), allowed));
    }
    Ok(core)
}

/// The desktop's permission to paste, kept beside the history. Every page hears when it comes or goes.
struct PastePermission {
    store: Arc<Store>,
    app: AppHandle,
}

const PASTE_TOKEN: &str = "paste_token";

impl vf_output::PasteMemory for PastePermission {
    fn token(&self) -> Option<String> {
        self.store.meta(PASTE_TOKEN).ok().flatten().filter(|t| !t.is_empty())
    }

    fn keep(&self, token: Option<&str>) {
        if let Err(e) = self.store.set_meta(PASTE_TOKEN, token.unwrap_or_default()) {
            log::error!("keeping the permission to paste: {e:#}");
        }
        if let Some(core) = self.app.try_state::<Arc<Core>>() {
            CapabilitiesEvent(core.report()).emit(&self.app).ok();
        }
    }
}

#[cfg(feature = "e2e")]
fn output_for(caps: &Capabilities, permission: Arc<PastePermission>) -> vf_output::Output {
    if headless() {
        let sink = crate::e2e::E2eDir::current().sink();
        log::info!("headless: delivering to {}", sink.display());
        let fingers = || {
            crate::e2e::keys::echo_paste();
            crate::e2e::keys::any_down()
        };
        let output = vf_output::Output::file_sink(&sink, Some(Arc::new(fingers)));
        return if crate::e2e::pretended().is_some() { output.with_ladder(&caps.inject) } else { output };
    }
    vf_output::Output::new(caps, permission)
}

#[cfg(not(feature = "e2e"))]
fn output_for(caps: &Capabilities, permission: Arc<PastePermission>) -> vf_output::Output {
    vf_output::Output::new(caps, permission)
}

/// The history of VoiceFlow 1 that can still be copied.
pub fn v1_waiting(core: &Core) -> Option<PathBuf> {
    let v1 = Profile::current().v1_db().filter(|p| p.is_file())?;
    (!core.stand_in.load(Ordering::Acquire) && core.store.imported_v1().is_ok_and(|done| !done)).then_some(v1)
}

/// Copies VoiceFlow 1's history, meetings and keys. Its folder is only read.
pub fn import_v1(core: &Core, v1: &Path) -> anyhow::Result<vf_store::ImportReport> {
    let report = core.store.import_v1(v1)?;
    for (preset, id) in &report.keyring {
        match vf_llm::secrets::migrate_v1(preset, id) {
            Ok(true) => log::info!("v1 key for {preset} copied to provider:{}", id.0),
            Ok(false) => {}
            Err(e) => log::warn!("v1 key for {preset}: {e:#}"),
        }
    }
    // Meetings v1 was closed on.
    recover_recordings(core, |r| r.imported_from_v1);
    Ok(report)
}

/// Repairs the recordings VoiceFlow closed on, and returns those that can be written down.
pub fn recover_recordings(core: &Core, wanted: impl Fn(&Recording) -> bool) -> Vec<RecordingId> {
    let rows = core.store.recordings().unwrap_or_default();
    let stale = rows.into_iter().filter(|r| matches!(r.state, RecordingState::Recording | RecordingState::Paused));
    let stale: Vec<Recording> = stale.filter(|r| wanted(r)).collect();
    let mut repaired = Vec::new();
    // Repairing writes to the file, so one that is still v1's is left as it is.
    let ours: Vec<Recording> = stale.iter().filter(|r| core.store.owns(&r.audio_path)).cloned().collect();
    let fixed = vf_meetings::recover(&core.paths.recordings, &ours);
    for mut r in stale {
        match fixed.iter().find(|f| f.id == r.id) {
            Some(f) => {
                r.duration_ms = f.duration_ms;
                r.channels = f.channels;
                r.state = RecordingState::Recovered;
                if f.duration_ms > 0 && !r.imported_from_v1 {
                    repaired.push(r.id);
                }
            }
            None if r.audio_path.is_file() => r.state = RecordingState::Finished,
            None => {
                r.state = RecordingState::Finished;
                r.transcript =
                    JobState::Failed { error: "VoiceFlow closed while recording, and the file is gone".into() };
            }
        }
        r.updated_at = now_iso();
        if let Err(e) = core.store.update_recording(&r) {
            log::error!("recovering recording {}: {e:#}", r.id.0);
        }
    }
    repaired
}

/// Moves to the configured microphone. A running microphone test moves along; a take ends on the one it has.
pub fn reopen_mic(core: &Arc<Core>) {
    if !headless() {
        core.mics.choose(core.settings().audio.input);
    }
}

#[cfg(target_os = "linux")]
fn ensure_desktop_file() {
    let profile = Profile::current();
    if profile.kind == vf_core::ProfileKind::Test {
        return;
    }
    let Some(dir) = dirs::data_dir().map(|d| d.join("applications")) else { return };
    let path = dir.join(format!("{}.desktop", profile.app_id));
    if path.exists() {
        return;
    }
    let Ok(exe) = std::env::current_exe() else { return };
    let body = format!(
        "[Desktop Entry]\nType=Application\nName={}\nComment=Voice to text\nExec={}\nIcon=voiceflow\n\
         Terminal=false\nCategories=Utility;Accessibility;\nNoDisplay=true\n",
        profile.name,
        exe.display()
    );
    match std::fs::create_dir_all(&dir).and_then(|_| std::fs::write(&path, body)) {
        Ok(()) => log::info!("installed {}", path.display()),
        Err(e) => log::warn!("could not install {}: {e}", path.display()),
    }
}

/// Starts the key as soon as the user allows it, and tells the pages when that changes.
async fn follow_permission(core: Arc<Core>, at_start: bool) {
    let mut watch = vf_platform::permission::Watch::new(at_start);
    loop {
        tokio::time::sleep(vf_platform::permission::LOOK_EVERY).await;
        let allowed = vf_platform::permission::allowed().unwrap_or(false);
        let step = watch.look(allowed, core.hotkeys.lock().await.is_some());
        if step.changed {
            log::info!("the permission to hear and press keys is {}", if allowed { "given" } else { "gone" });
            CapabilitiesEvent(core.report()).emit(&core.app).ok();
        }
        if step.start {
            tauri::async_runtime::spawn(start_hotkeys(core.clone()));
        }
    }
}

async fn start_hotkeys(core: Arc<Core>) {
    #[cfg(target_os = "linux")]
    ensure_desktop_file();
    let s = core.settings();
    let (tx, rx) = mpsc::channel(32);
    match vf_input::start(&core.caps_now(), &s.hotkeys.method, &s.hotkeys, tx).await {
        Ok(h) => {
            log::info!("hotkeys ready: {:?} {:?}", h.method(), h.triggers());
            if let Some(mut changes) = h.changes() {
                // The user can edit the desktop's settings file at any time, and the key then comes another way.
                let core = core.clone();
                tauri::async_runtime::spawn(async move {
                    while changes.changed().await.is_ok() {
                        CapabilitiesEvent(core.report()).emit(&core.app).ok();
                    }
                });
            }
            *core.hotkeys.lock().await = Some(h);
            *lock(&core.hotkey_error) = None;
        }
        Err(e) => {
            log::warn!("hotkeys unavailable, continuing without them: {e:#}");
            *lock(&core.hotkey_error) = Some(format!("{e:#}"));
        }
    }
    CapabilitiesEvent(core.report()).emit(&core.app).ok();
    handle_keys(core, rx).await;
}

/// Acts on key edges until the backend goes away.
pub async fn handle_keys(core: Arc<Core>, mut rx: mpsc::Receiver<vf_input::KeyEdge>) {
    use vf_input::{Action, KeyEdge};
    while let Some(edge) = rx.recv().await {
        let action = match edge {
            KeyEdge::Down(action) | KeyEdge::Up { action, .. } => action,
        };
        if !core.hands.edge(&edge, || trigger(&core, action), Instant::now()) {
            log::debug!("hotkeys: {} was the app's own paste", action.id());
            continue;
        }
        match edge {
            KeyEdge::Down(Action::PasteLast) => {
                // Its own task: the paste waits for the key to come up, which is a later edge on this channel.
                let core = core.clone();
                tauri::async_runtime::spawn(async move {
                    if let Err(e) = crate::commands::paste_last_impl(&core).await {
                        log::warn!("paste last: {}", e.message);
                    }
                });
            }
            KeyEdge::Down(Action::FixLast) => crate::windows::open_fix_last(&core.app),
            edge => {
                if let Some(event) = take_event(edge) {
                    core.send(event);
                }
            }
        }
    }
}

/// The keys `action` is on: what the desktop says, which can differ from what was asked for, else the settings.
fn trigger(core: &Core, action: vf_input::Action) -> String {
    use vf_input::Action;
    let given = core.hotkeys.try_lock().ok().and_then(|h| {
        let given = h.as_ref()?.triggers().into_iter().find(|(a, t)| *a == action && !t.is_empty())?;
        Some(given.1)
    });
    let hotkeys = core.settings().hotkeys;
    let set = match action {
        Action::Hold => hotkeys.hold,
        Action::Toggle => hotkeys.toggle,
        Action::FixLast => hotkeys.fix_last,
        Action::PasteLast => hotkeys.paste_last,
        Action::LanguageHold => hotkeys.language_hold,
    };
    given.or(set.map(|c| c.to_string())).unwrap_or_default()
}

/// What a key edge means to the take machine, if it is about dictation.
fn take_event(edge: vf_input::KeyEdge) -> Option<vf_core::Event> {
    use vf_input::{Action, KeyEdge};
    match edge {
        KeyEdge::Down(Action::Hold) => Some(vf_core::Event::KeyDown(TalkKey::Main)),
        KeyEdge::Down(Action::LanguageHold) => Some(vf_core::Event::KeyDown(TalkKey::Language)),
        KeyEdge::Down(Action::Toggle) => Some(vf_core::Event::TogglePress),
        KeyEdge::Up { action, held } => {
            let key = match action {
                Action::Hold => TalkKey::Main,
                Action::LanguageHold => TalkKey::Language,
                _ => return None,
            };
            Some(vf_core::Event::KeyUp { key, held_ms: held.as_millis() as u64 })
        }
        _ => None,
    }
}

fn spawn_partials(core: Arc<Core>) {
    let mut rx = core.stt.partials();
    tauri::async_runtime::spawn(async move {
        loop {
            match rx.recv().await {
                Ok((s, text)) => {
                    crate::events::PartialEvent { s, text }.emit(&core.app).ok();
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
    let terminal = matches!(u.state, JobState::Done | JobState::Failed { .. } | JobState::Idle);
    let Some(mut rec) = core.store.recording(u.id)? else {
        if terminal {
            vf_meetings::forget_pieces(&core.paths.recordings, u.id);
        }
        return Ok(());
    };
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
    if terminal && u.kind == JobKind::Transcribe {
        crate::meetings::transcript_ended(core, u.id);
        // After a failure they stay, so pressing the button again goes on from there.
        if !matches!(u.state, JobState::Failed { .. }) {
            vf_meetings::forget_pieces(&core.paths.recordings, u.id);
        }
    }
    core.emit_job(u.id, u.kind, u.state);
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

#[cfg(test)]
#[cfg(feature = "e2e")]
mod tests {
    use super::*;
    use std::time::Duration;
    use vf_core::{Delivery, Effect, Machine};
    use vf_input::{Action, Hands, HotkeyEvent, Watchdog};

    const PRESS: HotkeyEvent = HotkeyEvent::Pressed(Action::Hold);
    const RELEASE: HotkeyEvent = HotkeyEvent::Released(Action::Hold);
    /// From the end of the take to its text: a GPU decode's usual tail.
    const DECODE: Duration = Duration::from_millis(100);

    /// These tests run on the wall clock, beside other builds. The old 2.15 s wait still fails them.
    const BUSY_MS: u64 = 400;

    struct Ran {
        begins: usize,
        ends: usize,
        landed: String,
        delivery: Option<Delivery>,
        end_to_text: Duration,
    }

    /// Plays key events, at their millisecond, through the real watchdog, key tracker, reducer and output pipeline.
    /// `heard` is what the desktop reports; `down` is when a finger is really on the keys. A paste sent while one is
    /// down lands as an escape code.
    async fn play(heard: &[(u64, HotkeyEvent)], down: &'static [(u64, u64)]) -> Ran {
        let t0 = Instant::now();
        let fingers = move || {
            let now = t0.elapsed().as_millis() as u64;
            down.iter().any(|(from, to)| (*from..*to).contains(&now))
        };
        let dir = tempfile::tempdir().unwrap();
        let sink = dir.path().join("out.txt");
        let hands = Arc::new(Hands::default());
        let on_keys = hands.clone();
        let out = vf_output::Output::file_sink(&sink, Some(Arc::new(fingers)))
            .with_modifier_probe(Arc::new(move || on_keys.on_keys(Instant::now())));
        let (mut wd, mut machine) = (Watchdog::new(None), Machine::default());
        let mut ran = Ran { begins: 0, ends: 0, landed: String::new(), delivery: None, end_to_text: Duration::ZERO };
        let mut paste = None;
        for (at, ev) in heard {
            tokio::time::sleep_until((t0 + Duration::from_millis(*at)).into()).await;
            for edge in wd.event(*ev, t0.elapsed()) {
                assert!(hands.edge(&edge, || "Ctrl+Super".into(), Instant::now()));
                let Some(event) = take_event(edge) else { continue };
                let mut effects = machine.step(event, *at);
                if let Some(Effect::OpenMic(s)) = effects.last().cloned() {
                    effects.extend(machine.step(vf_core::Event::MicOpened(s), *at));
                }
                ran.begins += effects.iter().filter(|e| matches!(e, Effect::Begin { .. })).count();
                if effects.iter().any(|e| matches!(e, Effect::Seal(_))) {
                    ran.ends += 1;
                    let (out, ended) = (out.clone(), Instant::now());
                    paste = Some(tokio::spawn(async move {
                        tokio::time::sleep(DECODE).await;
                        let d = out.deliver("hello", None, &vf_core::Output::default()).await.unwrap();
                        (d, ended.elapsed())
                    }));
                }
            }
        }
        if let Some(p) = paste {
            let (d, took) = p.await.unwrap();
            ran.delivery = Some(d);
            ran.end_to_text = took;
        }
        ran.landed = std::fs::read_to_string(&sink).unwrap_or_default();
        ran
    }

    #[track_caller]
    fn pasted_once(r: &Ran, within_ms: u64) {
        assert_eq!((r.begins, r.ends, r.landed.as_str()), (1, 1, "hello"), "{:?}", r.delivery);
        assert!(
            r.end_to_text < Duration::from_millis(within_ms + BUSY_MS),
            "text came {:?} after the take ended",
            r.end_to_text
        );
    }

    #[tokio::test]
    async fn tap_to_start_tap_to_finish() {
        let r = play(&[(0, PRESS), (120, RELEASE), (1000, PRESS), (1120, RELEASE)], &[(0, 130), (1000, 1130)]).await;
        pasted_once(&r, 350);
    }

    #[tokio::test]
    async fn hold_to_talk() {
        let r = play(&[(0, PRESS), (900, RELEASE)], &[(0, 940)]).await;
        pasted_once(&r, 250);
    }

    #[tokio::test]
    async fn a_slow_second_press_pastes_after_it_ends() {
        let r = play(&[(0, PRESS), (120, RELEASE), (1000, PRESS), (1400, RELEASE)], &[(0, 130), (1000, 1430)]).await;
        pasted_once(&r, 650);
    }

    /// Hyprland's old binds: the press arrives and the release never does.
    #[tokio::test]
    async fn binds_that_lose_the_release_still_paste() {
        let r = play(&[(0, PRESS), (1000, PRESS)], &[(0, 130), (1000, 1400)]).await;
        pasted_once(&r, 700);
    }

    /// Hyprland's `bind` + `bindr` on `global` report every edge twice.
    #[tokio::test]
    async fn doubled_edges_are_one_take() {
        let r = play(&[(0, PRESS), (1, PRESS), (900, RELEASE), (901, RELEASE)], &[(0, 920)]).await;
        pasted_once(&r, 250);
    }

    #[tokio::test]
    async fn a_key_that_never_comes_up_copies_and_never_types_an_escape_code() {
        let r = play(&[(0, PRESS), (120, RELEASE), (1000, PRESS)], &[(0, 130), (1000, 60_000)]).await;
        assert!(matches!(r.delivery, Some(Delivery::NotPasted { .. })), "{:?}", r.delivery);
        assert_eq!(r.landed, "");
    }

    /// What the system says about the hold key at a millisecond.
    struct Says(Instant, fn(u64) -> Option<bool>);

    impl vf_input::KeyState for Says {
        fn down(&mut self, _: Action) -> Option<bool> {
            (self.1)(self.0.elapsed().as_millis() as u64)
        }
    }

    /// Runs `heard` beside a key state for `for_ms`: how many takes began, and when each ended.
    async fn beside(heard: &[(u64, HotkeyEvent)], says: fn(u64) -> Option<bool>, for_ms: u64) -> (usize, Vec<u64>) {
        let t0 = Instant::now();
        let ms = || t0.elapsed().as_millis() as u64;
        let (raw, raw_rx) = mpsc::unbounded_channel();
        let (tx, mut edges) = mpsc::channel(8);
        let pump = vf_input::pump_checked(raw_rx, tx, Watchdog::new(None), Some(Box::new(Says(t0, says))));
        let pump = tokio::spawn(pump);
        let heard = heard.to_vec();
        let presses = tokio::spawn(async move {
            for (at, ev) in heard {
                tokio::time::sleep_until((t0 + Duration::from_millis(at)).into()).await;
                raw.send(ev).unwrap();
            }
            std::future::pending::<()>().await;
        });
        let (mut machine, mut begins, mut ends) = (Machine::default(), 0, vec![]);
        let over = t0 + Duration::from_millis(for_ms);
        while let Ok(Some(edge)) = tokio::time::timeout_at(over.into(), edges.recv()).await {
            let Some(event) = take_event(edge) else { continue };
            let mut effects = machine.step(event, ms());
            if let Some(Effect::OpenMic(s)) = effects.last().cloned() {
                effects.extend(machine.step(vf_core::Event::MicOpened(s), ms()));
            }
            begins += effects.iter().filter(|e| matches!(e, Effect::Begin { .. })).count();
            if effects.iter().any(|e| matches!(e, Effect::Seal(_))) {
                ends.push(ms());
            }
        }
        presses.abort();
        pump.abort();
        (begins, ends)
    }

    #[tokio::test]
    async fn a_hold_whose_release_got_lost_ends_soon_after_the_keys_come_up() {
        let (begins, ends) = beside(&[(0, PRESS)], |t| Some(t < 1200), 2500).await;
        assert_eq!((begins, ends.len()), (1, 1), "{ends:?}");
        assert!((1375..1500 + BUSY_MS).contains(&ends[0]), "keys up at 1200, take ended at {}", ends[0]);
    }

    #[tokio::test]
    async fn the_key_check_never_ends_a_take_that_a_tap_started() {
        let tap = |t| Some(t < 120);
        assert_eq!(beside(&[(0, PRESS), (120, RELEASE)], tap, 1500).await, (1, vec![]));
        assert_eq!(beside(&[(0, PRESS)], tap, 1500).await, (1, vec![]), "the tap's release got lost");
        let (begins, ends) = beside(&[(0, PRESS), (900, PRESS)], |t| Some(!(120..900).contains(&t)), 1500).await;
        assert_eq!((begins, ends.len()), (1, 1), "the second press still ends it: {ends:?}");
    }

    #[tokio::test]
    async fn a_key_check_that_fails_or_cannot_see_the_key_ends_nothing() {
        let blind: [fn(u64) -> Option<bool>; 3] =
            [|_| None, |_| Some(false), |t| if t < 700 { Some(true) } else { None }];
        for says in blind {
            let (begins, ends) = beside(&[(0, PRESS), (1500, RELEASE)], says, 1800).await;
            assert_eq!((begins, ends.len()), (1, 1));
            assert!(ends[0] >= 1500, "ended at {}, before the key came up", ends[0]);
        }
    }
}
