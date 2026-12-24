// A panic in app runtime code takes the whole tray app down: handle the error, or `#[allow(clippy::unwrap_used, reason = "...")]`
// a proven invariant. Tests are exempt (clippy.toml).
#![deny(clippy::unwrap_used, clippy::expect_used)]

pub mod cli;
pub mod commands;
pub mod core;
#[cfg(feature = "e2e")]
pub mod e2e;
pub mod events;
mod idle;
mod meetings;
pub mod notices;
pub mod pill;
mod take;
pub mod transcribe_cli;
mod tray;
mod windows;

use cli::Cli;
use tauri::{Manager, RunEvent};

pub fn specta_builder() -> tauri_specta::Builder<tauri::Wry> {
    use commands::*;
    use events::*;
    tauri_specta::Builder::<tauri::Wry>::new()
        .commands(tauri_specta::collect_commands![
            get_settings,
            set_settings,
            get_capabilities,
            open_system_settings,
            allow_paste,
            engine_info,
            get_paths,
            notices,
            v1_waiting,
            import_v1,
            reset_all,
            dictation_start,
            dictation_stop,
            dictation_cancel,
            pill_state,
            paste_last,
            list_devices,
            mic_test,
            list_models,
            download_model,
            cancel_download,
            delete_model,
            select_model,
            import_model_file,
            history_list,
            history_edit,
            history_delete,
            stats,
            learning_metrics,
            dictionary_list,
            dictionary_upsert,
            dictionary_set_status,
            dictionary_delete,
            suggestions_list,
            suggestion_answer,
            providers_list,
            provider_upsert,
            provider_delete,
            provider_test,
            provider_models,
            meeting_sources,
            meeting_start,
            meeting_pause,
            meeting_resume,
            meeting_stop,
            recordings_list,
            recording_get,
            recording_update,
            recording_delete,
            recording_transcribe,
            recording_summarize,
            recording_cancel_job,
            recording_export,
            recording_import,
            fix_last_apply,
            history_set_saved,
            history_retention_preview,
            history_retranscribe,
            history_audio,
            open_dashboard,
            quit,
        ])
        .events(tauri_specta::collect_events![
            PhaseEvent,
            LevelEvent,
            PillEvent,
            PartialEvent,
            DeliveredEvent,
            TakeEvent,
            ModelEvent,
            MeetingEvent,
            JobEvent,
            CapabilitiesEvent,
            LearnedEvent,
        ])
        .dangerously_cast_bigints_to_number()
        .mocks()
}

fn on_forwarded(app: &tauri::AppHandle, argv: Vec<String>) {
    match cli::parse_forwarded(&argv) {
        Ok(cli) => handle_cli(app, cli),
        Err(e) => log::warn!("bad forwarded argv {argv:?}: {e}"),
    }
}

fn handle_cli(app: &tauri::AppHandle, cli: Cli) {
    use vf_core::Event;
    let Some(core) = app.try_state::<std::sync::Arc<core::Core>>().map(|s| s.inner().clone()) else {
        log::warn!("command before startup finished: {cli:?}");
        return;
    };
    match cli {
        Cli::Gui => {
            if let Err(e) = windows::open_dashboard(app, "") {
                log::error!("open dashboard: {e}");
            }
        }
        Cli::Ptt { action, audio_file } => {
            if let Some(path) = audio_file {
                *core::lock(&core.pending_audio) = Some(path);
            }
            // A compositor's release bind fires on the first key up; the rest of the chord may still be down.
            if matches!(action, cli::PttAction::Stop | cli::PttAction::Toggle) {
                core.hands.unseen_key(std::time::Instant::now());
            }
            core.send(match action {
                cli::PttAction::Start => Event::CliStart,
                cli::PttAction::Stop => Event::CliStop,
                cli::PttAction::Toggle => Event::CliToggle,
                cli::PttAction::Cancel => Event::Cancel,
            });
        }
        #[cfg(feature = "e2e")]
        Cli::E2eCall { command, args, out } => e2e::call(app, command, args, out),
        #[cfg(feature = "e2e")]
        Cli::Headless | Cli::E2eWait { .. } => {}
        Cli::Doctor { .. } | Cli::SttWorker | Cli::Transcribe { .. } => {}
    }
}

/// One program per profile: the plugin names its lock after `identifier`, which `run` sets from the profile.
fn single_instance() -> tauri::plugin::TauriPlugin<tauri::Wry> {
    tauri_plugin_single_instance::Builder::new().callback(|app, argv, _cwd| on_forwarded(app, argv)).build()
}

/// The log plugin stops the whole app when it can't write its file.
fn log_folder(path: &std::path::Path) -> Option<tauri_plugin_log::Target> {
    let file = path.join("voiceflow.log");
    std::fs::create_dir_all(path)
        .and_then(|()| std::fs::OpenOptions::new().append(true).create(true).open(file))
        .ok()?;
    Some(tauri_plugin_log::Target::new(tauri_plugin_log::TargetKind::Folder {
        path: path.into(),
        file_name: Some("voiceflow".into()),
    }))
}

/// The pages may play audio from these folders only.
fn allow_audio(app: &tauri::App, paths: &vf_core::Paths) {
    let mut dirs = vec![paths.recordings.clone(), paths.audio.clone(), paths.takes.clone()];
    // Rows an earlier 2.0 imported still play v1's own files.
    if let Some(v1) = vf_core::Profile::current().v1_db() {
        dirs.extend(["recordings", "audio"].map(|d| v1.with_file_name(d)));
    }
    for dir in dirs {
        if let Err(e) = app.asset_protocol_scope().allow_directory(&dir, true) {
            log::error!("audio in {} can't be played: {e}", dir.display());
        }
    }
}

pub fn run(cli: Cli) {
    let specta = specta_builder();
    let profile = vf_core::Profile::current();
    let mut logs = vec![tauri_plugin_log::Target::new(tauri_plugin_log::TargetKind::Stdout)];
    logs.extend(log_folder(&profile.paths().logs));
    let mut context = tauri::generate_context!();
    context.config_mut().identifier = profile.app_id.clone();
    let mut builder = tauri::Builder::default();
    if profile.starts_at_login() {
        // The entry's name is fixed, because packages change the program's own and the old entry would stay behind.
        builder = builder.plugin(tauri_plugin_autostart::Builder::new().app_name(profile.name).build());
    }
    // Starting at login must not take the focus from whatever the user is typing in.
    #[cfg(target_os = "macos")]
    {
        builder = builder.activate_ignoring_other_apps(false);
    }
    #[allow(clippy::expect_used, reason = "nothing runs without the Tauri app; failing to build it is fatal")]
    let app = builder
        .plugin(single_instance())
        .plugin(
            tauri_plugin_log::Builder::new()
                .level(log::LevelFilter::Info)
                .level_for(
                    "voiceflow_lib",
                    std::env::var("VOICEFLOW_LOG").ok().and_then(|v| v.parse().ok()).unwrap_or(log::LevelFilter::Info),
                )
                .targets(logs)
                .build(),
        )
        .plugin(tauri_plugin_dialog::init())
        .invoke_handler(specta.invoke_handler())
        .setup(move |app| {
            // tao makes every app a regular one with a Dock icon, whatever LSUIElement in Info.plist says.
            #[cfg(target_os = "macos")]
            app.set_activation_policy(tauri::ActivationPolicy::Accessory);
            specta.mount_events(app)?;
            log::info!("{} in {}, {}", profile.name, profile.data_dir.display(), vf_core::channel_mark());
            allow_audio(app, &profile.paths());
            let handle = app.handle().clone();
            #[cfg(feature = "e2e")]
            e2e::start_events(&handle);
            let core = core::start(&handle).map_err(|e| -> Box<dyn std::error::Error> { format!("{e:#}").into() })?;
            #[cfg(feature = "e2e")]
            e2e::start_control(&handle);
            if core::headless() {
                log::info!(
                    "headless-ready t_ms={} pid={} data={}",
                    core::since_start_ms(),
                    std::process::id(),
                    core::data_dir().display()
                );
                return Ok(());
            }
            tray::build(&handle)?;
            windows::sync_overlay(&core);
            log::info!("tray-ready t_ms={} pid={}", core::since_start_ms(), std::process::id());
            if cli != Cli::Gui {
                handle_cli(&handle, cli);
            } else if !core.notices.is_empty()
                && let Err(e) = windows::open_dashboard(&handle, "")
            {
                log::error!("open dashboard: {e}");
            }
            Ok(())
        })
        .build(context)
        .expect("build tauri app");
    app.run(|_, event| {
        // Closing the last window keeps the tray app alive; only Quit exits.
        if let RunEvent::ExitRequested { api, code: None, .. } = event {
            api.prevent_exit();
        }
    });
}

#[cfg(test)]
mod tests {
    #[test]
    fn export_bindings() {
        // Writes only on change, so the frontend checks running in parallel (scripts/check.sh) never read a
        // half-written file; drift still shows as a git diff.
        let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../src/lib/bindings.ts");
        let tmp = std::env::temp_dir().join(format!("vf-bindings-{}.ts", std::process::id()));
        super::specta_builder()
            .export(
                specta_typescript::Typescript::default()
                    .header("// @ts-nocheck\n// Generated by tauri-specta from app/src-tauri. Do not edit.\n"),
                &tmp,
            )
            .expect("export bindings");
        let fresh = std::fs::read_to_string(&tmp).unwrap();
        std::fs::remove_file(&tmp).unwrap();
        if std::fs::read_to_string(path).ok().as_deref() != Some(fresh.as_str()) {
            std::fs::write(path, fresh).unwrap();
        }
    }
}
