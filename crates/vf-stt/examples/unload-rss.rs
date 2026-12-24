//! Loads a model into a supervised worker, prints the worker's memory, unloads it, and checks the pid is gone.
//!
//!     cargo run -p vf-stt --example unload-rss -- [--model m.gguf] [--compute cpu|auto|gpu]
//!
//! The model defaults to `$VF_STT_MODEL`. The Silero VAD model must sit in the model's directory. Linux only
//! for the memory numbers (`/proc/<pid>/status`).
#![allow(clippy::print_stdout, clippy::print_stderr, reason = "command-line example: output is the point")]
use std::time::Instant;
use vf_core::{ComputePref, ModelFamily, ModelId, ModelRole, ModelSpec};
use vf_stt::Supervisor;

const DEFAULT_MODEL: &str = "/data/voiceflow-v2/evidence/stt/models/cohere-transcribe-2.0-nano-Q4_K_M.gguf";

fn mem(pid: u32) -> String {
    match std::fs::read_to_string(format!("/proc/{pid}/status")) {
        Ok(s) => s
            .lines()
            .filter(|l| ["VmRSS:", "RssAnon:", "RssFile:", "State:"].iter().any(|k| l.starts_with(k)))
            .map(|l| l.split_whitespace().collect::<Vec<_>>().join(" "))
            .collect::<Vec<_>>()
            .join(", "),
        Err(_) => "gone".into(),
    }
}

fn main() -> anyhow::Result<()> {
    let args: Vec<String> = std::env::args().collect();
    if args.get(1).map(String::as_str) == Some("stt-worker") {
        std::process::exit(vf_stt::worker_main());
    }
    let mut model = std::env::var("VF_STT_MODEL").unwrap_or_else(|_| DEFAULT_MODEL.into());
    let mut compute = ComputePref::Cpu;
    let mut it = args.iter().skip(1);
    while let Some(a) = it.next() {
        match a.as_str() {
            "--model" => model = it.next().cloned().unwrap_or_default(),
            "--compute" => {
                compute = match it.next().map(String::as_str) {
                    Some("gpu") => ComputePref::Gpu,
                    Some("auto") => ComputePref::Auto,
                    _ => ComputePref::Cpu,
                }
            }
            other => anyhow::bail!("unknown argument {other}"),
        }
    }
    let rt = tokio::runtime::Builder::new_current_thread().enable_all().build()?;
    rt.block_on(async move {
        let sup = Supervisor::new(std::env::current_exe()?, tokio::runtime::Handle::current());
        let spec = ModelSpec {
            id: ModelId("custom:unload-rss".into()),
            name: "unload-rss".into(),
            family: ModelFamily::CohereTranscribe,
            file: model.clone(),
            url: String::new(),
            mirror: None,
            bytes: 0,
            sha256: String::new(),
            languages: vec![],
            vocabulary: false,
            word_timestamps: false,
            role: ModelRole::Default,
            gpu_recommended: false,
        };
        for round in 1..=2 {
            let t = Instant::now();
            let info = sup.load(&spec, model.as_ref(), compute).await?;
            let pid = sup.worker_pid().ok_or_else(|| anyhow::anyhow!("no worker after load"))?;
            println!(
                "round {round}: loaded in {} ms on {}; worker {pid}: {}",
                t.elapsed().as_millis(),
                info.backend,
                mem(pid)
            );
            let t = Instant::now();
            sup.unload().await;
            println!(
                "round {round}: unloaded in {} ms; info={:?} worker_pid={:?}; /proc/{pid}: {}",
                t.elapsed().as_millis(),
                sup.info(),
                sup.worker_pid(),
                mem(pid)
            );
            anyhow::ensure!(sup.info().is_none() && mem(pid) == "gone", "worker {pid} survived the unload");
        }
        println!("unload-rss: ok");
        anyhow::Ok(())
    })
}
