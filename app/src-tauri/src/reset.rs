//! Erase everything: all this profile keeps in its data folder and its key store goes, and the app goes on as after a
//! first start. The speech models stay unless the user wants them gone too: they are big, and the same for everyone.
//!
//! It goes by names this app gives its files, so a file somebody else put into the folder stays. Nothing outside the
//! folder is touched, and a link is taken away without what it leads to. A part that fails does not stop the others.

use crate::commands::{AppError, FILES, settings_changed};
use crate::core::{Core, lock, make_folders};
use crate::events::CapabilitiesEvent;
use crate::{crash, logs, report};
use serde::{Deserialize, Serialize};
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::Duration;
use tauri::Manager;
use tauri_specta::Event;
use vf_core::{ModelStatus, Paths, Settings};

#[derive(Debug, Clone, Default, Serialize, Deserialize, specta::Type)]
pub struct Erased {
    /// What is still there and why, one sentence each. Empty: everything is gone.
    pub left: Vec<String>,
}

const STOPPING: Duration = Duration::from_secs(5);

fn busy(why: &str) -> AppError {
    AppError::new("busy", why)
}

pub async fn all(core: &Arc<Core>, models: bool) -> Result<Erased, AppError> {
    let _one = FILES.try_lock().map_err(|_| busy("VoiceFlow is still copying or erasing your files"))?;
    if lock(&core.meeting).is_some() {
        return Err(busy("A meeting is being recorded. Stop it first."));
    }
    if core.store.unfinished_takes().is_ok_and(|t| !t.is_empty()) {
        return Err(busy("A dictation is still running. Let it finish first."));
    }
    stop_work(core).await;

    let (c, mut left) = (core.clone(), Vec::new());
    let blocking = tauri::async_runtime::spawn_blocking(move || {
        let mut left = keys(&c);
        // Before the database: an open session or a late answer of the desktop would write its token into the new one.
        c.output.forget();
        match c.store.start_over(&c.paths.db) {
            Ok(()) => c.stand_in.store(false, Ordering::Release),
            Err(e) => left.push(format!("Your history, words and settings could not all be erased: {e:#}.")),
        }
        left.extend(files(&c.paths, models));
        make_folders(&c.paths);
        left
    });
    match blocking.await {
        Ok(l) => left.extend(l),
        Err(_) => left.push("Erasing stopped half way. Try it again.".into()),
    }

    let old = core.settings();
    core.use_settings(Settings::default());
    settings_changed(core, &old, &Settings::default()).await;
    core.mics.forget();
    CapabilitiesEvent(core.report()).emit(&core.app).ok();
    lock(&core.notices).clear();
    crash::forget();
    report::forget();
    for w in core.app.webview_windows().values() {
        if let Err(e) = w.clear_all_browsing_data() {
            left.push(format!("The window's own storage could not be erased: {e}."));
        }
    }
    log::info!(
        "everything was erased, speech models {}, {} parts left",
        if models { "too" } else { "kept" },
        left.len()
    );
    if !models {
        crate::commands::load_chosen(core.clone());
    }
    Ok(Erased { left })
}

/// Ends what would write its files again, and lets go of those that are open.
async fn stop_work(core: &Core) {
    if let Some(id) = lock(&core.mic_test).take() {
        core.mics.stop(id);
    }
    let mut specs = core.models();
    specs.push(vf_stt::catalog::vad());
    specs.iter().for_each(|m| core.downloader.cancel(&m.id));
    core.store.recordings().unwrap_or_default().iter().for_each(|r| core.jobs.cancel(r.id));
    core.jobs.set_llm(None);
    crate::updates::forget(core).await;
    let loading = || specs.iter().any(|m| matches!(core.downloader.status(m), ModelStatus::Downloading { .. }));
    let since = std::time::Instant::now();
    while (loading() || !core.jobs.is_idle()) && since.elapsed() < STOPPING {
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    core.meet_stt.unload().await;
    core.stt.unload().await;
}

/// Deletes the API keys. The key store can't be asked which ones are ours, so it goes by the services: the ones the user
/// has, while their rows are still there, and the ones VoiceFlow comes with. Keys of VoiceFlow 1 have other names.
fn keys(core: &Core) -> Vec<String> {
    let mut left = Vec::new();
    let mut services = vf_llm::presets();
    match core.store.providers() {
        Ok(own) => services.extend(own),
        Err(_) => left.push("Your list of services could not be read, so a key of one may still be stored.".into()),
    }
    services.sort_by(|a, b| a.id.0.cmp(&b.id.0));
    services.dedup_by(|a, b| a.id == b.id);
    for s in services {
        if let Err(e) = vf_llm::secrets::delete(&s.id) {
            left.push(format!("The key for {} is still stored: {e:#}.", s.name));
        }
    }
    left
}

/// Deletes the files the database does not look after.
fn files(paths: &Paths, models: bool) -> Vec<String> {
    let mut parts = vec![
        (&paths.takes, "The recordings of your dictations"),
        (&paths.audio, "The older recordings of your dictations"),
        (&paths.recordings, "The recordings of your meetings"),
        (&paths.exports, "The transcripts you exported"),
    ];
    if models {
        parts.push((&paths.models, "The speech models"));
    }
    let own = [
        ("backups", "The older copies of your history"),
        ("secrets.json", "The file with your keys"),
        ("updates", "The updater's files"),
    ];
    let named = parts.iter().filter_map(|(p, what)| Some((p.file_name()?.to_str()?, *what))).chain(own);
    let mut left: Vec<String> =
        named.filter_map(|(name, what)| said(what, vf_core::clear_inside(&paths.data_dir, name))).collect();
    left.extend(if paths.logs.is_symlink() {
        said("The logs", vf_core::clear_inside(&paths.data_dir, "logs"))
    } else if paths.logs.is_dir() {
        said("The logs", logs::clear(&paths.logs))
    } else {
        None
    });
    left
}

fn said(what: &str, done: std::io::Result<Vec<impl AsRef<Path>>>) -> Option<String> {
    match done {
        Ok(links) if links.is_empty() => None,
        Ok(_) => Some(format!("{what} were partly links to another place, and the files there are still there.")),
        Err(e) => Some(format!("{what} could not all be erased: {e}.")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    fn left_in(dir: &Path) -> Vec<String> {
        let mut all: Vec<PathBuf> = std::fs::read_dir(dir).unwrap().map(|e| e.unwrap().path()).collect();
        all.sort();
        all.iter().map(|p| p.file_name().unwrap().to_string_lossy().into_owned()).collect()
    }

    fn full(root: &Path) -> Paths {
        let paths = Paths::under(root.to_path_buf());
        make_folders(&paths);
        for f in [
            "takes/a.wav",
            "audio/v1-history_1.wav",
            "recordings/meeting.wav",
            "exports/standup.txt",
            "backups/voiceflow-schema1.db",
            "secrets.json",
            "logs/voiceflow.log",
            "logs/speech.log",
            "logs/crash.json",
            "models/one.gguf",
            "theirs.txt",
        ] {
            std::fs::create_dir_all(root.join(f).parent().unwrap()).unwrap();
            std::fs::write(root.join(f), "x").unwrap();
        }
        paths
    }

    #[test]
    fn every_file_of_ours_goes_and_the_models_when_asked() {
        let dir = tempfile::tempdir().unwrap();
        let paths = full(dir.path());
        assert_eq!(files(&paths, false), [] as [String; 0]);
        assert_eq!(left_in(dir.path()), ["logs", "models", "theirs.txt"]);
        assert_eq!(left_in(&paths.logs), ["voiceflow.log"]);
        assert_eq!(std::fs::metadata(paths.logs.join("voiceflow.log")).unwrap().len(), 0);
        assert_eq!(left_in(&paths.models), ["one.gguf"]);
        assert_eq!(files(&paths, true), [] as [String; 0]);
        assert_eq!(left_in(dir.path()), ["logs", "theirs.txt"]);
    }

    #[cfg(unix)]
    #[test]
    fn what_lies_behind_a_link_survives_and_the_user_hears_of_it() {
        let (dir, out) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        let paths = full(dir.path());
        let far = out.path().join("far.wav");
        std::fs::write(&far, "x").unwrap();
        std::os::unix::fs::symlink(&far, paths.takes.join("link.wav")).unwrap();
        std::fs::remove_dir_all(&paths.logs).unwrap();
        std::os::unix::fs::symlink(out.path(), &paths.logs).unwrap();
        let left = files(&paths, true);
        assert_eq!(left.len(), 2, "{left:?}");
        assert!(left[0].starts_with("The recordings of your dictations were partly links"), "{left:?}");
        assert!(left[1].starts_with("The logs were partly links"), "{left:?}");
        assert!(far.exists());
        assert_eq!(left_in(dir.path()), ["theirs.txt"]);
    }
}
