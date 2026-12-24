//! Feeds a WAV through the supervised worker in 100 ms pushes at real-time pace, then finishes.
//!
//!     cargo run -p vf-stt --example dictate -- <audio.wav> [--model m.gguf] [--compute cpu|auto|gpu] [--runs N]
//!     cargo run -p vf-stt --example dictate -- <audio.wav> --file [--channel left|right]
//!
//! The model defaults to `$VF_STT_MODEL`. The Silero VAD model must sit in the model's directory.
#![allow(clippy::print_stdout, clippy::print_stderr, reason = "command-line example: output is the point")]
use std::path::PathBuf;
use std::time::{Duration, Instant};
use vf_core::{
    Channel, ComputePref, FileJob, ModelFamily, ModelId, ModelRole, ModelSpec, SessionId, SpeechEngine, SttOptions,
};
use vf_stt::Supervisor;

const DEFAULT_MODEL: &str = "/data/voiceflow-v2/evidence/stt/models/cohere-transcribe-2.0-nano-Q4_K_M.gguf";
const EXPECTED: &str =
    "And so, my fellow Americans, ask not what your country can do for you, ask what you can do for your country.";

fn normalize(s: &str) -> String {
    s.to_lowercase()
        .chars()
        .map(|c| if c.is_alphanumeric() { c } else { ' ' })
        .collect::<String>()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

fn main() -> anyhow::Result<()> {
    let args: Vec<String> = std::env::args().collect();
    if args.get(1).map(String::as_str) == Some("stt-worker") {
        std::process::exit(vf_stt::worker_main());
    }
    let mut wav = None;
    let mut model = std::env::var("VF_STT_MODEL").unwrap_or_else(|_| DEFAULT_MODEL.into());
    let mut compute = ComputePref::Auto;
    let mut runs = 1usize;
    let mut file_mode = false;
    let mut channel = Channel::Mono;
    let mut it = args.iter().skip(1);
    while let Some(a) = it.next() {
        match a.as_str() {
            "--model" => model = it.next().cloned().unwrap_or_default(),
            "--runs" => runs = it.next().and_then(|n| n.parse().ok()).unwrap_or(1),
            "--file" => file_mode = true,
            "--channel" => {
                channel = match it.next().map(String::as_str) {
                    Some("left") => Channel::Left,
                    Some("right") => Channel::Right,
                    _ => Channel::Mono,
                }
            }
            "--compute" => {
                compute = match it.next().map(String::as_str) {
                    Some("cpu") => ComputePref::Cpu,
                    Some("gpu") => ComputePref::Gpu,
                    _ => ComputePref::Auto,
                }
            }
            _ => wav = Some(PathBuf::from(a)),
        }
    }
    let wav = wav.ok_or_else(|| anyhow::anyhow!("usage: dictate <audio.wav> [--model m.gguf]"))?;
    let pcm = vf_stt::worker::read_wav(&wav, Channel::Mono).map_err(|f| anyhow::anyhow!(f.message))?;
    let rt = tokio::runtime::Builder::new_current_thread().enable_all().build()?;
    rt.block_on(async move {
        let sup = Supervisor::new(std::env::current_exe()?, tokio::runtime::Handle::current());
        let spec = ModelSpec {
            id: ModelId("custom:dictate".into()),
            name: "dictate".into(),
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
        let t = Instant::now();
        let info = sup.load(&spec, model.as_ref(), compute).await?;
        println!("load_ms={} (worker {} ms) backend={}", t.elapsed().as_millis(), info.load_ms, info.backend);
        if file_mode {
            let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel::<vf_core::Piece>();
            let (model_path, opts) = (model.into(), SttOptions::default());
            let job = FileJob { model: spec, model_path, compute, wav, ch: channel, opts, from: 0 };
            let progress = tokio::spawn(async move {
                while let Some(p) = rx.recv().await {
                    println!("progress={:.2}", p.progress);
                }
            });
            let r = sup.transcribe_file(job, tx).await?;
            let _ = progress.await;
            println!(
                "file decode_ms={} audio_ms={} segments={}",
                r.timings.decode_ms,
                r.timings.audio_ms,
                r.segments.len()
            );
            for s in &r.segments {
                println!("  [{} -> {}] {}", s.start_ms, s.end_ms, s.text);
            }
            println!("text: {}", r.text);
            return anyhow::Ok(());
        }
        let mut partials = sup.partials();
        tokio::spawn(async move {
            while let Ok((s, text)) = partials.recv().await {
                println!("  partial[{}]: {text}", s.0);
            }
        });
        let mut all_match = true;
        for run in 0..runs {
            let s = SessionId(run as u64 + 1);
            sup.begin(s, SttOptions::default()).await?;
            let start = tokio::time::Instant::now();
            for (i, chunk) in pcm.chunks(1600).enumerate() {
                tokio::time::sleep_until(start + Duration::from_millis(100 * i as u64)).await;
                sup.push(s, chunk.to_vec())?;
            }
            tokio::time::sleep_until(start + Duration::from_millis(100 * pcm.len().div_ceil(1600) as u64)).await;
            let r = sup.finish(s).await?;
            let ok = normalize(&r.text) == normalize(EXPECTED);
            all_match &= ok;
            println!(
                "run={} tail_ms={} decode_ms={} audio_ms={} segments={} match={}",
                run + 1,
                r.timings.tail_ms,
                r.timings.decode_ms,
                r.timings.audio_ms,
                r.segments.len(),
                ok
            );
            println!("text: {}", r.text);
        }
        if !all_match {
            println!("expected: {EXPECTED}");
        }
        anyhow::Ok(())
    })
}
