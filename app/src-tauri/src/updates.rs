//! The updater in the app: when it may look, what the pages see, and the installation on quit. The rules are in the
//! crate `vf-update`. Without the feature `updater` that crate is not in the program and this says so.

use crate::commands::AppError;
use crate::core::Core;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use vf_core::{UpdateState, Updates, UpdatesOff};

/// A take is on, from the key going down to the text being delivered.
static TAKE: AtomicBool = AtomicBool::new(false);
/// Work on files that is in no queue: a take that is transcribed again.
static FILES: AtomicUsize = AtomicUsize::new(0);

pub fn take_is_on(on: bool) {
    TAKE.store(on, Ordering::SeqCst);
}

/// Holds updates back until it is dropped.
pub struct FileWork(());

pub fn file_work() -> FileWork {
    FILES.fetch_add(1, Ordering::SeqCst);
    FileWork(())
}

impl Drop for FileWork {
    fn drop(&mut self) {
        FILES.fetch_sub(1, Ordering::SeqCst);
    }
}

/// Is VoiceFlow doing something for the user that an update could slow down or cut off?
#[cfg_attr(not(feature = "updater"), allow(dead_code, reason = "only the updater asks"))]
fn busy(core: &Core) -> bool {
    TAKE.load(Ordering::SeqCst)
        || FILES.load(Ordering::SeqCst) > 0
        || crate::core::lock(&core.meeting).is_some()
        || !core.jobs.is_idle()
        || crate::commands::FILES.try_lock().is_err()
}

fn off(why: UpdatesOff) -> Updates {
    Updates { state: UpdateState::Off(why), version: env!("CARGO_PKG_VERSION").into(), last_check: None }
}

/// The list and the last look, for the problem report. The bucket is nobody's business.
pub fn for_the_report(core: &Core) -> String {
    let u = now(core);
    match (u.state, u.last_check) {
        (UpdateState::Off(why), _) => format!("off, {why:?}"),
        (_, None) => format!("{}, never looked", list_for(&u.version)),
        (_, Some(at)) => {
            let at = i64::try_from(at).ok().and_then(|at| time::OffsetDateTime::from_unix_timestamp(at).ok());
            let day = at.map(|t| format!("{} {:02}:{:02} UTC", t.date(), t.hour(), t.minute())).unwrap_or_default();
            format!("{}, last looked {day}", list_for(&u.version))
        }
    }
}

/// Somebody on a test version follows the list of test versions.
fn list_for(version: &str) -> &'static str {
    if version.contains('-') { "beta" } else { "stable" }
}

fn not_here() -> AppError {
    AppError::new("updates_off", "This VoiceFlow does not update itself")
}

#[cfg(feature = "updater")]
pub use on::*;
#[cfg(not(feature = "updater"))]
pub use without::*;

#[cfg(not(feature = "updater"))]
mod without {
    use super::*;
    use std::sync::Arc;

    pub fn start(_: &Arc<Core>) {}
    pub fn now(_: &Core) -> Updates {
        off(UpdatesOff::PackageManager)
    }
    pub fn check(_: &Core) -> Result<(), AppError> {
        Err(not_here())
    }
    pub async fn install(_: &Core) -> Result<(), AppError> {
        Err(not_here())
    }
    pub fn settings_changed(_: &Core) {}
    pub async fn forget(_: &Core) {}
    pub fn on_quit(_: &tauri::AppHandle) {}
}

#[cfg(feature = "updater")]
mod on {
    use super::*;
    use crate::events::UpdateEvent;
    use std::sync::{Arc, Weak};
    use std::time::Duration;
    use tauri::Manager;
    use tauri_specta::Event;
    use vf_core::{Profile, ProfileKind};
    use vf_update::{After, Config, Host, Install, Key, Updater};

    /// The start of the app is for the user, so the first look comes after this.
    const TICK: Duration = Duration::from_secs(120);
    const PAGES: &str = "https://infiniv.github.io/VoiceFlow";

    /// What `start` leaves for the others.
    struct Here {
        updater: Result<Arc<Updater>, UpdatesOff>,
        version: String,
    }

    struct Around(Weak<Core>);

    impl Host for Around {
        fn busy(&self) -> bool {
            self.0.upgrade().is_none_or(|core| busy(&core))
        }
        fn changed(&self, _: &UpdateState) {
            if let Some(core) = self.0.upgrade() {
                UpdateEvent(now(&core)).emit(&core.app).ok();
            }
        }
    }

    pub(super) fn config(profile: &Profile) -> Result<Config, UpdatesOff> {
        if profile.kind != ProfileKind::Release {
            return Err(UpdatesOff::NotInstalled);
        }
        let key = Key::parse(vf_update::KEY).ok_or(UpdatesOff::NoKey)?;
        let version = env!("CARGO_PKG_VERSION");
        config_for(profile, format!("{PAGES}/{}.json", list_for(version)), key, version)
    }

    pub fn config_for(profile: &Profile, url: String, key: Key, version: &str) -> Result<Config, UpdatesOff> {
        let exe = std::env::current_exe().map_err(|_| UpdatesOff::NotInstalled)?;
        let os = if cfg!(target_os = "macos") { "darwin" } else { std::env::consts::OS };
        Ok(Config {
            url,
            key,
            current: version.parse().map_err(|_| UpdatesOff::NotInstalled)?,
            dir: profile.data_dir.join("updates"),
            install: Install::detect(&exe, |name| std::env::var_os(name)),
            platform: format!("{os}-{}", std::env::consts::ARCH),
        })
    }

    /// Makes the updater, and looks for a release now and then for as long as the app runs.
    pub fn start(core: &Arc<Core>) {
        #[cfg(not(feature = "e2e"))]
        let (config, tick) = (config(Profile::current()), TICK);
        #[cfg(feature = "e2e")]
        let (config, tick) = match crate::e2e::updates::pretended() {
            Some((config, tick)) => (Ok(config), tick),
            None => (config(Profile::current()), TICK),
        };
        let version = config.as_ref().map_or(env!("CARGO_PKG_VERSION").into(), |c| c.current.to_string());
        let updater = config.map(|c| {
            log::info!("updates: {:?}", c.install);
            Arc::new(Updater::new(c, Arc::new(Around(Arc::downgrade(core)))))
        });
        if let Err(why) = &updater {
            log::info!("no updates: {why:?}");
        }
        let running = updater.as_ref().ok().cloned();
        core.app.manage(Here { updater, version });
        let (Some(updater), core) = (running, core.clone()) else { return };
        tauri::async_runtime::spawn(async move {
            loop {
                tokio::time::sleep(tick).await;
                let s = core.settings().general;
                if s.updates && s.onboarding_done && !s.offline && updater.due() {
                    updater.run(false).await;
                }
            }
        });
    }

    fn updater(core: &Core) -> Option<Arc<Updater>> {
        core.app.try_state::<Here>()?.updater.as_ref().ok().cloned()
    }

    pub fn now(core: &Core) -> Updates {
        let Some(here) = core.app.try_state::<Here>() else { return off(UpdatesOff::NotInstalled) };
        match &here.updater {
            Ok(u) => Updates { state: u.state(), version: here.version.clone(), last_check: u.last_check() },
            Err(why) => off(*why),
        }
    }

    /// "Check now". What comes of it is told by `UpdateEvent`.
    pub fn check(core: &Core) -> Result<(), AppError> {
        let updater = updater(core).ok_or_else(not_here)?;
        crate::commands::online()?;
        tauri::async_runtime::spawn(async move { updater.run(true).await });
        Ok(())
    }

    /// Installs what is ready and starts the new version, because the user said so.
    pub async fn install(core: &Core) -> Result<(), AppError> {
        let updater = updater(core).ok_or_else(not_here)?;
        let done = tauri::async_runtime::spawn_blocking(move || updater.install(true)).await;
        match done.map_err(|e| anyhow::anyhow!("{e}"))? {
            Ok(After::Restart) => core.app.request_restart(),
            Ok(After::Quit) => core.app.exit(0),
            Err(e @ vf_update::Fail::Busy) => return Err(AppError::new("busy", e.to_string())),
            Err(e) => return Err(AppError::new("not_installed", e.to_string())),
        }
        Ok(())
    }

    /// Switched off, a download that nobody waits for ends. "Stay offline" ends it by itself.
    pub fn settings_changed(core: &Core) {
        if !core.settings().general.updates
            && let Some(updater) = updater(core)
        {
            updater.stop();
        }
    }

    pub async fn forget(core: &Core) {
        if let Some(updater) = updater(core) {
            updater.forget().await;
        }
    }

    /// The last thing the app does. Nothing starts again by itself.
    pub fn on_quit(app: &tauri::AppHandle) {
        let Some(core) = app.try_state::<Arc<Core>>().map(|s| s.inner().clone()) else { return };
        let Some(updater) = updater(&core) else { return };
        if core.settings().general.updates && matches!(updater.state(), UpdateState::Ready { .. }) {
            // It logs how it went, and the old version stays if it did not.
            let _ = updater.install(false);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn work_on_files_counts_until_it_ends() {
        let (a, b) = (file_work(), file_work());
        drop(a);
        assert_eq!(FILES.load(Ordering::SeqCst), 1);
        drop(b);
        assert_eq!(FILES.load(Ordering::SeqCst), 0);
    }

    #[cfg(feature = "updater")]
    #[test]
    fn a_checkout_never_looks_for_updates_and_neither_does_a_build_without_a_key() {
        use vf_core::{Profile, ProfileKind};
        let mut profile = Profile::current().clone();
        for kind in [ProfileKind::Dev, ProfileKind::Test] {
            profile.kind = kind;
            assert!(matches!(on::config(&profile), Err(UpdatesOff::NotInstalled)), "{kind:?}");
        }
        profile.kind = ProfileKind::Release;
        let has_key = vf_update::Key::parse(vf_update::KEY).is_some();
        assert_eq!(on::config(&profile).err(), (!has_key).then_some(UpdatesOff::NoKey));
    }
}
