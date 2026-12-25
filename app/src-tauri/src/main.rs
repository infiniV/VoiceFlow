#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
#![allow(clippy::print_stdout, clippy::print_stderr, reason = "CLI entry point")]

use voiceflow_lib::cli::{self, Cli};

fn main() {
    voiceflow_lib::core::mark_start();
    let args: Vec<String> = std::env::args().skip(1).collect();
    vf_platform::console::attach(&args);
    let cli = match cli::parse(&args) {
        Ok(cli) => cli,
        Err(e) => {
            eprintln!("voiceflow: {e}\n\n{}", cli::USAGE);
            std::process::exit(2);
        }
    };
    let profile = vf_core::Profile::current();
    let refusal = match &cli {
        // Neither opens the data folder.
        Cli::Doctor { .. } | Cli::SttWorker => None,
        #[cfg(feature = "e2e")]
        Cli::Headless if profile.kind != vf_core::ProfileKind::Test => {
            Some("--headless needs a folder of its own in VOICEFLOW_DATA_DIR.".into())
        }
        _ => profile.refusal(),
    };
    if let Some(why) = refusal {
        eprintln!("voiceflow: {why}");
        std::process::exit(2);
    }
    #[cfg(feature = "e2e")]
    match &cli {
        Cli::Headless => voiceflow_lib::core::set_headless(),
        Cli::E2eWait { event, contains, since, timeout_s } => {
            std::process::exit(voiceflow_lib::e2e::events::wait_cli(event, contains, *since, *timeout_s))
        }
        other => {
            if let Some(code) = voiceflow_lib::e2e::control::forward(other, &args) {
                std::process::exit(code);
            }
        }
    }
    match cli {
        Cli::SttWorker => {
            voiceflow_lib::crash::watch_worker();
            std::process::exit(vf_stt::worker_main())
        }
        Cli::Doctor { .. } => println!("{}", vf_platform::doctor_json()),
        Cli::Transcribe { file, format, model, out } => {
            std::process::exit(voiceflow_lib::transcribe_cli::run(file, format, model, out))
        }
        cli => {
            voiceflow_lib::crash::watch("the app");
            vf_platform::linux_env::apply();
            voiceflow_lib::run(cli);
        }
    }
}
