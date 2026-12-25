//! Speech benchmark: fixture clips through the speech worker or the bare model, one JSON line per clip.
//! `bench/stt/bench.py` prepares the clips and turns the lines into tables.
//!
//!     vf-bench run --manifest m.jsonl --model x.gguf --vad silero.gguf --out o.jsonl [--policy worker] [--compute gpu]
//!                      with --live 1 also the live words of the pill, on a clock that counts the real decodes
//!     vf-bench learn|rules --runs o.jsonl ...  the text layer over finished transcripts
//!     vf-bench words ...    word timestamps for each clip
//!     vf-bench probe ...    random windows of speech: how often is the transcript empty, and what recovers it
//!                      with --windows 0 each clip as it is, also with very little speech in it
//!     vf-bench diarize ...  speaker turns for each clip
//!
//! `--policy worker` is the app's own code (`vf_stt::worker::Dictation`), so it cannot drift from the app. Its cut
//! settings can be changed: `worker,pause=700,min=8000,whole=0`. `--policy raw` gives the model the whole clip.
#![allow(clippy::print_stdout, clippy::print_stderr, reason = "command-line tool: output is the point")]
mod probe;
mod replay;
mod text;

use anyhow::{Context, Result, anyhow, bail};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::io::Write;
use std::path::PathBuf;
use std::time::Instant;
use transcribe_cpp::{
    Backend, DiarizeOptions, ErrorKind, Model, ModelOptions, RunOptions, Session, TimestampKind, TranscriptStyle,
};

pub const RATE: usize = 16_000;

#[derive(Deserialize)]
struct Clip {
    id: String,
    set: String,
    audio: PathBuf,
}

#[derive(Serialize, Default)]
struct Row {
    id: String,
    set: String,
    text: String,
    audio_ms: u64,
    decode_ms: f64,
    decodes: usize,
    /// Audio decoded while the key was held, and after it was let go. The second is what the user waits for.
    held_audio_ms: u64,
    release_audio_ms: u64,
    cuts_ms: Vec<u64>,
    /// Highest speech probability of the VAD over the clip, and the audio it called speech.
    voice_peak: f32,
    voice_ms: u64,
    /// `--live 1`: what the pill showed while the clip played, with the time, and how long each look at the audio took.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    shown: Vec<(u64, String)>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    looks_ms: Vec<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    error: Option<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    words: Vec<(i64, i64, String)>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    turns: Vec<(i64, i64, i32)>,
}

pub struct Asr {
    session: Session,
    opts: RunOptions,
}

pub struct Out {
    pub text: String,
    pub ms: f64,
    pub error: Option<String>,
    words: Vec<(i64, i64, String)>,
}

impl Asr {
    pub fn decode(&mut self, pcm: &[f32]) -> Out {
        let t = Instant::now();
        let r = self.session.run(pcm, &self.opts);
        let ms = t.elapsed().as_secs_f64() * 1e3;
        match r {
            Ok(t) => Out {
                text: t.text.trim().into(),
                ms,
                error: None,
                words: t.words.into_iter().map(|w| (w.t0_ms, w.t1_ms, w.text)).collect(),
            },
            Err(e) => {
                // Another program's memory use is not a property of the model: such a run is worthless.
                if matches!(e.kind(), ErrorKind::OutOfMemory | ErrorKind::Backend) {
                    eprintln!("GPU failure, nothing scored: {e}");
                    std::process::exit(75);
                }
                let kept = matches!(e.kind(), ErrorKind::OutputRepetition)
                    .then(|| e.partial().map(|p| p.text.trim().to_string()))
                    .flatten();
                Out { text: kept.unwrap_or_default(), ms, error: Some(e.to_string()), words: Vec::new() }
            }
        }
    }
}

struct Args(HashMap<String, String>);

impl Args {
    fn parse(it: impl Iterator<Item = String>) -> Result<Args> {
        let mut m = HashMap::new();
        let mut it = it;
        while let Some(k) = it.next() {
            let key = k.strip_prefix("--").ok_or_else(|| anyhow!("unexpected argument {k}"))?;
            m.insert(key.to_string(), it.next().ok_or_else(|| anyhow!("--{key} needs a value"))?);
        }
        Ok(Args(m))
    }
    fn get(&self, k: &str) -> Option<&str> {
        self.0.get(k).map(String::as_str)
    }
    fn need(&self, k: &str) -> Result<&str> {
        self.get(k).ok_or_else(|| anyhow!("--{k} is required"))
    }
}

fn vm(key: &str) -> u64 {
    let s = std::fs::read_to_string("/proc/self/status").unwrap_or_default();
    s.lines()
        .find_map(|l| l.strip_prefix(key)?.trim_start_matches(':').trim().split(' ').next()?.parse::<u64>().ok())
        .unwrap_or(0)
        / 1024
}

fn main() -> Result<()> {
    let mut argv = std::env::args().skip(1);
    let cmd =
        argv.next().ok_or_else(|| anyhow!("usage: vf-bench run|words|probe|diarize|learn|rules --manifest ..."))?;
    let a = Args::parse(argv)?;
    if let "learn" | "rules" = cmd.as_str() {
        let mut out = std::io::BufWriter::new(std::fs::File::create(a.need("out")?)?);
        let runs = a.need("runs")?;
        return match cmd.as_str() {
            "learn" => text::learn(a.need("manifest")?, runs, a.need("rules-out")?, &mut out),
            _ => text::rules(runs, &mut out),
        };
    }
    let sets: Option<HashSet<String>> = a.get("sets").map(|s| s.split(',').map(String::from).collect());
    let limit: usize = a.get("limit").map_or(Ok(usize::MAX), str::parse)?;
    let mut per_set: HashMap<String, usize> = HashMap::new();
    let clips: Vec<Clip> = std::fs::read_to_string(a.need("manifest")?)?
        .lines()
        .map(serde_json::from_str::<Clip>)
        .collect::<Result<Vec<_>, _>>()?
        .into_iter()
        .filter(|c| sets.as_ref().is_none_or(|s| s.contains(&c.set)))
        .filter(|c| {
            let n = per_set.entry(c.set.clone()).or_default();
            *n += 1;
            *n <= limit
        })
        .collect();
    if clips.is_empty() {
        bail!("no clips selected");
    }
    let gpu = a.get("compute") != Some("cpu");
    let model_path = a.need("model")?;
    let mut out = std::io::BufWriter::new(std::fs::File::create(a.need("out")?)?);

    let policy = a.get("policy").unwrap_or("worker");
    if cmd == "run" && policy != "raw" {
        return replay::run(&clips, policy, &a, gpu, &mut out);
    }

    transcribe_cpp::init_backends_default()?;
    let backend = if gpu { Backend::Auto } else { Backend::Cpu };
    let t = Instant::now();
    let model = Model::load_with(model_path, &ModelOptions { backend, ..Default::default() })
        .with_context(|| format!("loading {model_path}"))?;
    let device = model.device().map(|d| format!("{}:{}", d.kind, d.description)).unwrap_or_else(|_| model.backend());

    if cmd == "diarize" {
        let mut s = model.diarize_session()?;
        for c in &clips {
            let pcm = read(&c.audio)?;
            let t = Instant::now();
            let turns = s.run(&pcm, &DiarizeOptions::default())?;
            let row = Row {
                id: c.id.clone(),
                set: c.set.clone(),
                audio_ms: ms(pcm.len()),
                decode_ms: t.elapsed().as_secs_f64() * 1e3,
                turns: turns.into_iter().map(|t| (t.t0_ms, t.t1_ms, t.speaker_id)).collect(),
                ..Default::default()
            };
            writeln!(out, "{}", serde_json::to_string(&row)?)?;
        }
        return Ok(());
    }

    let vocabulary: Vec<String> = match a.get("vocab") {
        Some(p) => {
            std::fs::read_to_string(p)?.lines().map(str::trim).filter(|l| !l.is_empty()).map(Into::into).collect()
        }
        None => Vec::new(),
    };
    let opts = RunOptions {
        timestamps: if cmd == "words" { TimestampKind::Word } else { TimestampKind::None },
        language: a.get("lang").filter(|l| *l != "auto").map(Into::into),
        transcript_style: match a.get("style") {
            Some("clean") => TranscriptStyle::Clean,
            Some("verbatim") => TranscriptStyle::Verbatim,
            _ => TranscriptStyle::Default,
        },
        prompt: a.get("prompt").map(Into::into),
        vocabulary,
        ..Default::default()
    };
    let mut asr = Asr { session: model.session()?, opts };
    asr.decode(&vec![0.0; RATE]);
    let load_ms = t.elapsed().as_millis();
    let vad_model = Model::load_with(a.need("vad")?, &ModelOptions { backend: Backend::Cpu, ..Default::default() })?;
    let mut vad = probe::Vad::new(&vad_model)?;
    asr.decode(&read(&clips[0].audio)?);

    if cmd == "probe" {
        let clips = clips.iter().map(|c| (&*c.id, &*c.set, &*c.audio)).collect::<Vec<_>>();
        let windows = a.get("windows").map_or(Ok(3), str::parse)?;
        println!("{device}");
        return probe::run(&clips, windows, a.get("retry-all").is_some(), &mut asr, &mut vad, &mut out);
    }

    let started = Instant::now();
    let mut total = 0u64;
    for c in &clips {
        let pcm = read(&c.audio)?;
        total += ms(pcm.len());
        let o = asr.decode(&pcm);
        let row = Row {
            text: o.text,
            words: o.words,
            error: o.error,
            decode_ms: o.ms,
            decodes: 1,
            release_audio_ms: ms(pcm.len()),
            ..Default::default()
        };
        let row = Row { id: c.id.clone(), set: c.set.clone(), audio_ms: ms(pcm.len()), ..row };
        writeln!(out, "{}", serde_json::to_string(&row)?)?;
    }
    out.flush()?;
    println!(
        "{}",
        serde_json::json!({
            "model": model_path, "device": device, "load_ms": load_ms, "clips": clips.len(), "audio_s": total / 1000,
            "wall_s": started.elapsed().as_secs(), "rss_mb": vm("VmRSS"), "peak_rss_mb": vm("VmHWM"),
            "anon_mb": vm("RssAnon"),
        })
    );
    Ok(())
}

pub fn ms(samples: usize) -> u64 {
    (samples * 1000 / RATE) as u64
}

pub fn read(p: &std::path::Path) -> Result<Vec<f32>> {
    vf_stt::worker::read_wav(p, vf_core::Channel::Mono).map_err(|f| anyhow!(f.message))
}
