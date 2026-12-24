//! The `stt-worker` side: a request loop over an [`Engine`], with VAD-cut incremental decoding.
use crate::protocol::{self, Request, Response};
use std::io::{Read, Write};
use std::path::Path;
use std::sync::mpsc;
use std::time::Instant;
use vf_core::{Channel, ComputePref, EngineInfo, ModelSpec, SessionId, SttOptions, SttResult, SttTimings, TimedText};

pub const RATE: usize = 16_000;

/// An engine failure; `gpu` marks a fault the supervisor answers with a CPU-only restart.
#[derive(Debug, Clone, PartialEq)]
pub struct Fault {
    pub message: String,
    pub gpu: bool,
}

impl Fault {
    pub fn new(message: impl Into<String>) -> Fault {
        Fault { message: message.into(), gpu: false }
    }
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Decoded {
    pub text: String,
    pub language: Option<String>,
    /// `(start_ms, end_ms, text)` relative to the decoded clip.
    pub segments: Vec<(u64, u64, String)>,
}

pub trait Engine {
    fn load(&mut self, spec: &ModelSpec, path: &Path, compute: ComputePref) -> Result<EngineInfo, Fault>;
    fn decode(&mut self, pcm: &[f32], opts: &SttOptions, timestamps: bool) -> Result<Decoded, Fault>;
    /// Longest clip `decode` accepts, in samples.
    fn max_samples(&self) -> usize {
        28 * RATE
    }
    /// Samples per VAD frame, or `None` when no VAD model is loaded.
    fn vad_frame(&self) -> Option<usize>;
    /// Feeds the VAD stream; returns speech probabilities of the frames it completed.
    fn vad_feed(&mut self, pcm: &[f32]) -> Vec<f32>;
    fn vad_reset(&mut self);
    /// Speech spans `(start, end)` in samples over a whole clip, or `None` without VAD.
    fn vad_spans(&mut self, pcm: &[f32]) -> Option<Vec<(usize, usize)>>;
}

const SPEECH: f32 = 0.5;
/// Silence that ends a segment while the key is held.
const CUT_SILENCE_MS: usize = 300;
/// Audio kept after the last speech frame of a cut segment.
const CUT_PAD_MS: usize = 150;
/// Segments shorter than this keep growing instead of being cut.
const MIN_SEGMENT_MS: usize = 1_000;
/// A tail with less speech than this is noise and is not decoded.
const MIN_SPEECH_MS: usize = 250;

struct Dictation {
    s: SessionId,
    opts: SttOptions,
    pcm: Vec<f32>,
    seg_start: usize,
    frames_scored: usize,
    speech_in_segment: bool,
    speech_samples: usize,
    last_speech_end: Option<usize>,
    pieces: Vec<TimedText>,
    language: Option<String>,
    decode_ms: u64,
    fault: Option<Fault>,
}

impl Dictation {
    fn new(s: SessionId, opts: SttOptions) -> Dictation {
        Dictation {
            s,
            opts,
            pcm: Vec::new(),
            seg_start: 0,
            frames_scored: 0,
            speech_in_segment: false,
            speech_samples: 0,
            last_speech_end: None,
            pieces: Vec::new(),
            language: None,
            decode_ms: 0,
            fault: None,
        }
    }

    fn text(&self) -> String {
        join(self.pieces.iter().map(|p| p.text.as_str()))
    }

    fn decode_span(&mut self, engine: &mut dyn Engine, start: usize, end: usize) {
        if end <= start || self.fault.is_some() {
            return;
        }
        let t = Instant::now();
        match engine.decode(&self.pcm[start..end], &self.opts, false) {
            Ok(d) => {
                if self.language.is_none() {
                    self.language = d.language;
                }
                let text = d.text.trim().to_string();
                if !text.is_empty() {
                    self.pieces.push(TimedText { start_ms: ms(start), end_ms: ms(end), text });
                }
            }
            Err(f) => self.fault = Some(f),
        }
        self.decode_ms += t.elapsed().as_millis() as u64;
    }

    /// Scores new audio and returns the end of a finished segment, if VAD found one.
    fn scan(&mut self, engine: &mut dyn Engine, from: usize) -> Option<usize> {
        let frame = engine.vad_frame()?;
        let probs = engine.vad_feed(&self.pcm[from..]);
        let cut_silence = CUT_SILENCE_MS * RATE / 1000;
        let pad = CUT_PAD_MS * RATE / 1000;
        let mut cut = None;
        for p in probs {
            let frame_end = (self.frames_scored + 1) * frame;
            self.frames_scored += 1;
            if p >= SPEECH {
                self.speech_in_segment = true;
                self.speech_samples += frame;
                self.last_speech_end = Some(frame_end);
                continue;
            }
            let (true, Some(speech_end)) = (self.speech_in_segment, self.last_speech_end) else { continue };
            let long_enough = speech_end.saturating_sub(self.seg_start) >= MIN_SEGMENT_MS * RATE / 1000;
            if long_enough && frame_end.saturating_sub(speech_end) >= cut_silence && cut.is_none() {
                cut = Some((speech_end + pad).min(self.pcm.len()));
                self.speech_in_segment = false;
                self.speech_samples = 0;
                self.last_speech_end = None;
            }
        }
        cut
    }

    fn push(&mut self, engine: &mut dyn Engine, pcm: Vec<f32>) -> bool {
        let at = self.pcm.len();
        self.pcm.extend_from_slice(&pcm);
        let mut decoded = false;
        if let Some(cut) = self.scan(engine, at) {
            let start = self.seg_start;
            self.decode_span(engine, start, cut);
            self.seg_start = cut;
            decoded = true;
        }
        let max = engine.max_samples();
        while self.pcm.len() - self.seg_start >= max {
            let start = self.seg_start;
            let end = start + max;
            self.decode_span(engine, start, end);
            self.seg_start = end;
            self.speech_samples = 0;
            decoded = true;
        }
        decoded
    }

    fn finish(mut self, engine: &mut dyn Engine, received: Instant) -> Result<SttResult, Fault> {
        let has_vad = engine.vad_frame().is_some();
        let tail_has_speech = !has_vad || self.speech_samples >= MIN_SPEECH_MS * RATE / 1000;
        engine.vad_reset();
        if tail_has_speech {
            let (start, end) = (self.seg_start, self.pcm.len());
            let min = RATE / 10;
            let start = if end - start < min { end.saturating_sub(min) } else { start };
            self.decode_span(engine, start, end);
        }
        if let Some(f) = self.fault.take() {
            return Err(f);
        }
        Ok(SttResult {
            text: self.text(),
            language: self.language.take(),
            segments: std::mem::take(&mut self.pieces),
            timings: SttTimings {
                audio_ms: ms(self.pcm.len()),
                decode_ms: self.decode_ms,
                tail_ms: received.elapsed().as_millis() as u64,
            },
        })
    }
}

fn ms(samples: usize) -> u64 {
    (samples * 1000 / RATE) as u64
}

fn join<'a>(parts: impl Iterator<Item = &'a str>) -> String {
    parts.map(str::trim).filter(|p| !p.is_empty()).collect::<Vec<_>>().join(" ")
}

/// Serves the protocol until `Shutdown` or EOF. Returns the process exit code.
pub fn serve(engine: &mut dyn Engine, input: impl Read + Send + 'static, mut output: impl Write) -> i32 {
    let (tx, rx) = mpsc::channel::<std::io::Result<Request>>();
    std::thread::spawn(move || {
        let mut input = input;
        loop {
            let msg = match protocol::read_frame(&mut input) {
                Ok(Some(body)) => protocol::decode::<Request>(&body),
                Ok(None) => return,
                Err(e) => Err(e),
            };
            let stop = msg.is_err();
            if tx.send(msg).is_err() || stop {
                return;
            }
        }
    });

    let mut session: Option<Dictation> = None;
    let mut loaded = false;
    let send = |out: &mut dyn Write, r: Response| protocol::write_frame(out, &r).is_ok();
    for msg in rx {
        let req = match msg {
            Ok(r) => r,
            Err(e) => {
                log::error!("stt-worker: bad frame: {e}");
                return 2;
            }
        };
        let ok = match req {
            Request::Load { spec, path, compute } => match engine.load(&spec, &path, compute) {
                Ok(info) => {
                    loaded = true;
                    send(&mut output, Response::Loaded(info))
                }
                Err(f) => send(&mut output, Response::Error { message: f.message, gpu_fault: f.gpu }),
            },
            Request::Begin { s, opts } => {
                engine.vad_reset();
                let mut d = Dictation::new(s, opts);
                if !loaded {
                    d.fault = Some(Fault::new("no model loaded"));
                }
                session = Some(d);
                true
            }
            Request::Push { s, pcm } => match session.as_mut() {
                Some(d) if d.s == s && d.fault.is_none() => {
                    if d.push(engine, pcm) {
                        let text = d.text();
                        send(&mut output, Response::Partial { s, text })
                    } else {
                        true
                    }
                }
                _ => true,
            },
            Request::Finish { s } => {
                let received = Instant::now();
                let r = match session.take() {
                    Some(d) if d.s == s => d.finish(engine, received),
                    _ => Err(Fault::new(format!("no session {}", s.0))),
                };
                match r {
                    Ok(res) => send(&mut output, Response::Final(res)),
                    Err(f) => send(&mut output, Response::Error { message: f.message, gpu_fault: f.gpu }),
                }
            }
            Request::Cancel { s } => {
                if session.as_ref().is_some_and(|d| d.s == s) {
                    session = None;
                    engine.vad_reset();
                }
                true
            }
            Request::File { wav, ch, opts } => {
                let r = if loaded {
                    transcribe_file(engine, &wav, ch, &opts, &mut |p| {
                        send(&mut output, Response::Progress(p));
                    })
                } else {
                    Err(Fault::new("no model loaded"))
                };
                match r {
                    Ok(res) => send(&mut output, Response::Final(res)),
                    Err(f) => send(&mut output, Response::Error { message: f.message, gpu_fault: f.gpu }),
                }
            }
            Request::Shutdown => return 0,
        };
        if !ok {
            return 3;
        }
    }
    0
}

/// Reads a WAV as 16 kHz mono f32, picking `ch` from a stereo file (Mono averages the channels).
pub fn read_wav(path: &Path, ch: Channel) -> Result<Vec<f32>, Fault> {
    let mut r = hound::WavReader::open(path).map_err(|e| Fault::new(format!("{}: {e}", path.display())))?;
    let spec = r.spec();
    let raw: Vec<f32> = match spec.sample_format {
        hound::SampleFormat::Float => r.samples::<f32>().collect::<Result<_, _>>(),
        hound::SampleFormat::Int => {
            let scale = (1i64 << (spec.bits_per_sample - 1)) as f32;
            r.samples::<i32>().map(|s| s.map(|v| v as f32 / scale)).collect::<Result<_, _>>()
        }
    }
    .map_err(|e| Fault::new(format!("{}: {e}", path.display())))?;
    let n = spec.channels.max(1) as usize;
    let mono: Vec<f32> = match (n, ch) {
        (1, _) => raw,
        (_, Channel::Left) => raw.chunks_exact(n).map(|f| f[0]).collect(),
        (_, Channel::Right) => raw.chunks_exact(n).map(|f| f[1]).collect(),
        (_, Channel::Mono) => raw.chunks_exact(n).map(|f| f.iter().sum::<f32>() / n as f32).collect(),
    };
    Ok(resample(&mono, spec.sample_rate as usize, RATE))
}

fn resample(pcm: &[f32], from: usize, to: usize) -> Vec<f32> {
    if from == to || pcm.is_empty() {
        return pcm.to_vec();
    }
    let n = pcm.len() * to / from;
    (0..n)
        .map(|i| {
            let pos = i as f64 * from as f64 / to as f64;
            let j = pos as usize;
            let frac = (pos - j as f64) as f32;
            let a = pcm[j.min(pcm.len() - 1)];
            let b = pcm[(j + 1).min(pcm.len() - 1)];
            a + (b - a) * frac
        })
        .collect()
}

/// Groups speech spans into decode chunks no longer than `max` samples.
pub fn chunks(spans: &[(usize, usize)], total: usize, max: usize) -> Vec<(usize, usize)> {
    let pad = RATE / 5;
    let mut out: Vec<(usize, usize)> = Vec::new();
    for &(s, e) in spans {
        let (s, e) = (s.saturating_sub(pad), (e + pad).min(total));
        let mut s = s;
        while e - s > max {
            out.push((s, s + max));
            s += max;
        }
        match out.last_mut() {
            Some(last) if e - last.0 <= max && s <= last.1 + RATE * 2 => last.1 = last.1.max(e),
            _ => out.push((s, e)),
        }
    }
    out
}

pub fn transcribe_file(
    engine: &mut dyn Engine,
    wav: &Path,
    ch: Channel,
    opts: &SttOptions,
    progress: &mut dyn FnMut(f32),
) -> Result<SttResult, Fault> {
    let started = Instant::now();
    let pcm = read_wav(wav, ch)?;
    let max = engine.max_samples();
    let gated = if opts.no_vad { None } else { engine.vad_spans(&pcm) };
    let spans = gated.unwrap_or_else(|| vec![(0, pcm.len())]);
    let plan = chunks(&spans, pcm.len(), max);
    let total: usize = plan.iter().map(|(s, e)| e - s).sum::<usize>().max(1);
    let mut done = 0;
    let mut segments = Vec::new();
    let mut language = None;
    progress(0.0);
    if plan.is_empty() {
        progress(1.0);
    }
    for (s, e) in plan {
        let d = engine.decode(&pcm[s..e], opts, true)?;
        language = language.or(d.language);
        if d.segments.is_empty() {
            let text = d.text.trim().to_string();
            if !text.is_empty() {
                segments.push(TimedText { start_ms: ms(s), end_ms: ms(e), text });
            }
        } else {
            for (a, b, text) in d.segments {
                let text = text.trim().to_string();
                if !text.is_empty() {
                    segments.push(TimedText { start_ms: ms(s) + a, end_ms: ms(s) + b, text });
                }
            }
        }
        done += e - s;
        progress(done as f32 / total as f32);
    }
    Ok(SttResult {
        text: join(segments.iter().map(|t| t.text.as_str())),
        language,
        segments,
        timings: SttTimings { audio_ms: ms(pcm.len()), decode_ms: started.elapsed().as_millis() as u64, tail_ms: 0 },
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const SPEECH_LEVEL: f32 = 0.1;

    struct Fake {
        vad: bool,
        decodes: Vec<usize>,
        pending: Vec<f32>,
    }

    impl Engine for Fake {
        fn load(&mut self, spec: &ModelSpec, _: &Path, _: ComputePref) -> Result<EngineInfo, Fault> {
            Ok(EngineInfo { model: spec.id.clone(), backend: "cpu".into(), load_ms: 0 })
        }
        fn decode(&mut self, pcm: &[f32], _: &SttOptions, _: bool) -> Result<Decoded, Fault> {
            self.decodes.push(pcm.len());
            Ok(Decoded { text: format!("w{}", pcm.len()), ..Default::default() })
        }
        fn vad_frame(&self) -> Option<usize> {
            self.vad.then_some(512)
        }
        fn vad_feed(&mut self, pcm: &[f32]) -> Vec<f32> {
            self.pending.extend_from_slice(pcm);
            let n = self.pending.len() / 512;
            let probs = self.pending[..n * 512]
                .chunks(512)
                .map(|f| if f.iter().any(|v| v.abs() > SPEECH_LEVEL) { 1.0 } else { 0.0 })
                .collect();
            self.pending.drain(..n * 512);
            probs
        }
        fn vad_reset(&mut self) {
            self.pending.clear();
        }
        fn vad_spans(&mut self, _: &[f32]) -> Option<Vec<(usize, usize)>> {
            self.vad.then(Vec::new)
        }
    }

    fn tone(ms: usize) -> Vec<f32> {
        vec![0.5; ms * RATE / 1000]
    }
    fn quiet(ms: usize) -> Vec<f32> {
        vec![0.0; ms * RATE / 1000]
    }

    #[test]
    fn pauses_cut_segments_and_finish_decodes_only_the_tail() {
        let mut e = Fake { vad: true, decodes: vec![], pending: vec![] };
        let mut d = Dictation::new(SessionId(1), SttOptions::default());
        let audio = [tone(1500), quiet(600), tone(1200), quiet(600), tone(800)].concat();
        for c in audio.chunks(1600) {
            d.push(&mut e, c.to_vec());
        }
        assert_eq!(e.decodes.len(), 2, "two pauses, two cuts while held");
        let r = d.finish(&mut e, Instant::now()).unwrap();
        assert_eq!(e.decodes.len(), 3);
        assert!(*e.decodes.last().unwrap() < 2 * RATE, "tail is the last phrase only: {:?}", e.decodes);
        assert_eq!(r.segments.len(), 3);
        assert_eq!(r.timings.audio_ms, 4700);
    }

    #[test]
    fn without_vad_finish_decodes_everything() {
        let mut e = Fake { vad: false, decodes: vec![], pending: vec![] };
        let mut d = Dictation::new(SessionId(1), SttOptions::default());
        d.push(&mut e, [tone(1000), quiet(1000), tone(1000)].concat());
        let r = d.finish(&mut e, Instant::now()).unwrap();
        assert_eq!(e.decodes, vec![3 * RATE]);
        assert_eq!(r.text, format!("w{}", 3 * RATE));
    }

    #[test]
    fn no_vad_decodes_a_file_the_voice_gate_calls_silent() {
        let dir = std::env::temp_dir().join(format!("vf-stt-ungated-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("quiet.wav");
        let spec = hound::WavSpec {
            channels: 1,
            sample_rate: 16_000,
            bits_per_sample: 16,
            sample_format: hound::SampleFormat::Int,
        };
        let mut w = hound::WavWriter::create(&path, spec).unwrap();
        for _ in 0..RATE {
            w.write_sample(100i16).unwrap();
        }
        w.finalize().unwrap();
        let mut e = Fake { vad: true, decodes: vec![], pending: vec![] };
        let mut text = |no_vad| {
            let opts = SttOptions { no_vad, ..Default::default() };
            transcribe_file(&mut e, &path, Channel::Mono, &opts, &mut |_| {}).unwrap().text
        };
        assert_eq!(text(false), "");
        assert_eq!(text(true), format!("w{RATE}"));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn chunks_merge_close_spans_and_split_long_ones() {
        let r = RATE;
        assert_eq!(chunks(&[(r, 2 * r), (3 * r, 4 * r)], 10 * r, 28 * r), vec![(r - r / 5, 4 * r + r / 5)]);
        let long = chunks(&[(0, 60 * r)], 60 * r, 28 * r);
        assert_eq!(long.len(), 3);
        assert!(long.iter().all(|(s, e)| e - s <= 28 * r));
    }

    #[test]
    fn stereo_channels_are_selectable() {
        let dir = std::env::temp_dir().join(format!("vf-stt-wav-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("s.wav");
        let spec = hound::WavSpec {
            channels: 2,
            sample_rate: 16_000,
            bits_per_sample: 16,
            sample_format: hound::SampleFormat::Int,
        };
        let mut w = hound::WavWriter::create(&path, spec).unwrap();
        for _ in 0..100 {
            w.write_sample(16384i16).unwrap();
            w.write_sample(-16384i16).unwrap();
        }
        w.finalize().unwrap();
        assert!(read_wav(&path, Channel::Left).unwrap().iter().all(|&v| v == 0.5));
        assert!(read_wav(&path, Channel::Right).unwrap().iter().all(|&v| v == -0.5));
        assert!(read_wav(&path, Channel::Mono).unwrap().iter().all(|&v| v == 0.0));
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
