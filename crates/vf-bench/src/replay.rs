//! Clips through the app's own dictation code, as fast as it goes. Decodes are kept in `--cache`, so runs that cut a
//! clip at the same place share the work.
use crate::{Args, Clip, RATE, Row, ms, read};
use anyhow::{Result, anyhow, bail};
use serde_json::{Value, json};
use std::collections::HashMap;
use std::hash::{Hash, Hasher};
use std::io::Write;
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};
use vf_core::{ComputePref, EngineInfo, Language, ModelFamily, ModelId, ModelRole, ModelSpec, SessionId, SttOptions};
use vf_stt::preview::Pace;
use vf_stt::tc::TcEngine;
use vf_stt::worker::{Cuts, Decoded, Dictation, Engine, Fault, SPEECH};

/// The app's engine, counting what it decodes.
struct Counted {
    engine: TcEngine,
    model: String,
    known: HashMap<String, (String, f64)>,
    cache: Option<std::fs::File>,
    decodes: usize,
    samples: usize,
    ms: f64,
    voice_peak: f32,
    voice: usize,
    /// Microseconds of all decodes in this run, for the clock of the live words.
    spent: Arc<AtomicU64>,
}

impl Counted {
    fn key(&self, pcm: &[f32], opts: &SttOptions) -> String {
        let mut h = std::hash::DefaultHasher::new();
        (&self.model, &opts.vocabulary, format!("{:?}", opts.language)).hash(&mut h);
        pcm.iter().for_each(|v| v.to_bits().hash(&mut h));
        format!("{:016x}-{}", h.finish(), pcm.len())
    }
}

impl Engine for Counted {
    fn load(&mut self, spec: &ModelSpec, path: &Path, compute: ComputePref) -> Result<EngineInfo, Fault> {
        self.engine.load(spec, path, compute)
    }
    fn decode(&mut self, pcm: &[f32], opts: &SttOptions, timestamps: bool) -> Result<Decoded, Fault> {
        self.decodes += 1;
        self.samples += pcm.len();
        let key = self.key(pcm, opts);
        if let Some((text, ms)) = self.known.get(&key) {
            self.ms += ms;
            self.spent.fetch_add((ms * 1e3) as u64, Ordering::Relaxed);
            return Ok(Decoded { text: text.clone(), ..Default::default() });
        }
        let t = Instant::now();
        let d = self.engine.decode(pcm, opts, timestamps)?;
        let ms = t.elapsed().as_secs_f64() * 1e3;
        self.ms += ms;
        self.spent.fetch_add((ms * 1e3) as u64, Ordering::Relaxed);
        if let Some(f) = &mut self.cache {
            let line = json!({"key": key, "text": d.text, "ms": ms});
            writeln!(f, "{line}").map_err(|e| Fault::new(e.to_string()))?;
        }
        self.known.insert(key, (d.text.clone(), ms));
        Ok(d)
    }
    fn max_samples(&self) -> usize {
        self.engine.max_samples()
    }
    fn vad_frame(&self) -> Option<usize> {
        self.engine.vad_frame()
    }
    fn vad_feed(&mut self, pcm: &[f32]) -> Vec<f32> {
        let probs = self.engine.vad_feed(pcm);
        self.voice_peak = probs.iter().fold(self.voice_peak, |a, p| a.max(*p));
        self.voice += probs.iter().filter(|p| **p >= SPEECH).count() * self.engine.vad_frame().unwrap_or(0);
        probs
    }
    fn vad_reset(&mut self) {
        self.engine.vad_reset();
    }
    fn vad_spans(&mut self, pcm: &[f32]) -> Option<Vec<(usize, usize)>> {
        self.engine.vad_spans(pcm)
    }
}

/// One take in real time, as far as the live words notice: audio that comes during a decode waits for its end. Returns
/// what the pill showed and when, and the time each look took.
fn live(e: &mut Counted, d: Dictation, pcm: &[f32], pace: &mut Pace) -> (Dictation, Vec<(u64, String)>, Vec<u64>) {
    let mut d = d.with_preview(e, *pace);
    let (mut shown, mut looks) = (Vec::new(), Vec::new());
    let (mut waiting, mut free_at) = (Vec::new(), 0.0);
    for (i, chunk) in pcm.chunks(RATE / 10).enumerate() {
        waiting.extend_from_slice(chunk);
        let now = (i + 1) as f64 * 100.0;
        if now < free_at {
            continue;
        }
        let spent = e.spent.clone();
        let before = spent.load(Ordering::Relaxed);
        let clock = move || now + (spent.load(Ordering::Relaxed) - before) as f64 / 1e3;
        let age = |ms: f64| Duration::from_secs_f64(ms / 1e3);
        d.push(e, std::mem::take(&mut waiting));
        free_at = clock();
        if d.wants_preview(age(free_at)) {
            let words = d.preview(e, || age(clock()), || false);
            let end = clock();
            looks.push((end - free_at) as u64);
            free_at = end;
            if !words.is_empty() {
                shown.push((end as u64, words));
            }
        }
    }
    d.push(e, waiting);
    *pace = d.pace().unwrap_or_default();
    (d, shown, looks)
}

/// `worker` is what the app ships; `worker,pause=700,min=8000,whole=0` changes the named settings (ms, or 0 and 1).
fn cuts(policy: &str) -> Result<Cuts> {
    let mut parts = policy.split(',');
    if parts.next() != Some("worker") {
        bail!("unknown policy {policy}: use raw or worker[,key=value]");
    }
    let mut c = Cuts::default();
    for kv in parts {
        let (k, v) = kv.split_once('=').ok_or_else(|| anyhow!("bad policy part {kv}"))?;
        let v: usize = v.parse()?;
        match k {
            "pause" => c.pause = v * RATE / 1000,
            "min" => c.min_segment = v * RATE / 1000,
            "whole" => c.whole = v != 0,
            _ => bail!("unknown policy key {k}"),
        }
    }
    Ok(c)
}

pub fn run(clips: &[Clip], policy: &str, a: &Args, gpu: bool, out: &mut impl Write) -> Result<()> {
    let cuts = cuts(policy)?;
    let model = a.need("model")?;
    let mut known = HashMap::new();
    let cache = match a.get("cache") {
        Some(p) => {
            for line in std::fs::read_to_string(p).unwrap_or_default().lines() {
                let Ok(v) = serde_json::from_str::<Value>(line) else { continue };
                let text = |k: &str| v[k].as_str().unwrap_or_default().to_string();
                known.insert(text("key"), (text("text"), v["ms"].as_f64().unwrap_or(0.0)));
            }
            Some(std::fs::OpenOptions::new().create(true).append(true).open(p)?)
        }
        None => None,
    };
    let mut e = Counted {
        engine: TcEngine::default(),
        model: model.into(),
        known,
        cache,
        decodes: 0,
        samples: 0,
        ms: 0.0,
        voice_peak: 0.0,
        voice: 0,
        spent: Arc::default(),
    };
    let spec = ModelSpec {
        id: ModelId("custom:bench".into()),
        name: "bench".into(),
        family: ModelFamily::CohereTranscribe,
        file: model.into(),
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
    let compute = if gpu { ComputePref::Auto } else { ComputePref::Cpu };
    let info = e.load(&spec, Path::new(model), compute).map_err(|f| anyhow!(f.message))?;
    if e.vad_frame().is_none() {
        bail!("no VAD model next to {model}: the app always has one");
    }
    let opts = SttOptions {
        language: a.get("lang").filter(|l| *l != "auto").map_or(Language::Auto, |l| Language::Code(l.into())),
        ..Default::default()
    };
    let started = Instant::now();
    let mut total = 0;
    let mut pace = Pace::default();
    for (i, c) in clips.iter().enumerate() {
        let pcm = read(&c.audio)?;
        total += ms(pcm.len());
        (e.decodes, e.samples, e.ms, e.voice_peak, e.voice) = (0, 0, 0.0, 0.0, 0);
        e.vad_reset();
        let mut d = Dictation::new(SessionId(i as u64 + 1), opts.clone(), cuts);
        let (mut shown, mut looks) = Default::default();
        if a.get("live").is_some() {
            (d, shown, looks) = live(&mut e, d, &pcm, &mut pace);
        } else {
            for chunk in pcm.chunks(RATE / 10) {
                d.push(&mut e, chunk.to_vec());
            }
        }
        let held = e.samples;
        let mut row = Row {
            id: c.id.clone(),
            set: c.set.clone(),
            audio_ms: ms(pcm.len()),
            held_audio_ms: ms(held),
            voice_peak: e.voice_peak,
            voice_ms: ms(e.voice),
            shown,
            looks_ms: looks,
            ..Default::default()
        };
        match d.finish(&mut e, Instant::now()) {
            Ok(r) => {
                row.text = r.text;
                row.cuts_ms = r.segments.iter().map(|s| s.end_ms).collect();
            }
            Err(f) if f.gpu => bail!("GPU failure, this run is worth nothing: {}", f.message),
            Err(f) => row.error = Some(f.message),
        }
        (row.decode_ms, row.decodes, row.release_audio_ms) = (e.ms, e.decodes, ms(e.samples - held));
        writeln!(out, "{}", serde_json::to_string(&row)?)?;
    }
    out.flush()?;
    let info = json!({
        "model": model, "device": info.backend, "policy": policy, "cuts": format!("{cuts:?}"), "clips": clips.len(),
        "audio_s": total / 1000, "wall_s": started.elapsed().as_secs(),
    });
    println!("{info}");
    Ok(())
}
