#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use voiceflow_lib::cli::{self, Cli};

fn main() {
    voiceflow_lib::core::mark_start();
    let args: Vec<String> = std::env::args().skip(1).collect();
    let cli = match cli::parse(&args) {
        Ok(cli) => cli,
        Err(e) => {
            eprintln!("voiceflow: {e}\n\n{}", cli::USAGE);
            std::process::exit(2);
        }
    };
    match cli {
        Cli::SttWorker => std::process::exit(vf_stt::worker_main()),
        Cli::Doctor { .. } => println!("{}", vf_platform::doctor_json()),
        Cli::Transcribe { file, format, model, out } => {
            std::process::exit(voiceflow_lib::transcribe_cli::run(file, format, model, out))
        }
        cli => {
            vf_platform::linux_env::apply();
            voiceflow_lib::run(cli);
        }
    }
}
