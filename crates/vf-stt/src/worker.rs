//! The `stt-worker` side: a request loop over an [`Engine`], cutting a long take at its pauses.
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

/// Speech probability from which a VAD frame counts as a voice.
pub const SPEECH: f32 = 0.5;
/// Audio kept after the last speech frame of a cut segment.
const CUT_PAD: usize = 150 * RATE / 1000;
/// Audio is looked at in steps this long.
const CHUNK: usize = RATE / 10;
/// Too short for a word, and the model refuses the shortest of them.
const MIN_DECODE: usize = RATE / 10;

/// Audio without a voice is decoded again with at least `CHECK_SILENCE` after it and no shorter than `CHECK_TOTAL`, to
/// see whether the model still hears words. Measured on 1,287 empty taps: docs/v2/evidence/speech.md.
const CHECK_SILENCE: usize = 3 * RATE;
const CHECK_TOTAL: usize = 6 * RATE;

/// When a take is cut into segments, in samples. The VAD only finds the pauses: it never decides what is decoded.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Cuts {
    /// Silence that ends a segment.
    pub pause: usize,
    /// Segments shorter than this keep growing instead of being cut.
    pub min_segment: usize,
    /// Never cut a take that fits in one decode.
    pub whole: bool,
}

impl Default for Cuts {
    fn default() -> Cuts {
        Cuts { pause: 700 * RATE / 1000, min_segment: 8 * RATE, whole: true }
    }
}

/// One take while it is recorded: audio goes in, finished segments are decoded, `finish` decodes the rest.
pub struct Dictation {
    s: SessionId,
    opts: SttOptions,
    cuts: Cuts,
    pcm: Vec<f32>,
    seg_start: usize,
    frames_scored: usize,
    /// End of the last voice in the open segment. `None`: the VAD heard none, which it also says of a whisper.
    last_speech_end: Option<usize>,
    pieces: Vec<TimedText>,
    language: Option<String>,
    decode_ms: u64,
    fault: Option<Fault>,
}

impl Dictation {
    pub fn new(s: SessionId, opts: SttOptions, cuts: Cuts) -> Dictation {
        Dictation {
            s,
            opts,
            cuts,
            pcm: Vec::new(),
            seg_start: 0,
            frames_scored: 0,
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

    /// Decodes the open segment up to `end` and starts the next one there.
    fn decode_to(&mut self, engine: &mut dyn Engine, end: usize) {
        let start = std::mem::replace(&mut self.seg_start, end);
        let voice = self.last_speech_end.take().is_some() || engine.vad_frame().is_none();
        if end <= start || self.fault.is_some() {
            return;
        }
        let t = Instant::now();
        match decode_checked(engine, &self.pcm[start..end], &self.opts, false, voice) {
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

    /// Scores new audio and returns where the open segment ends, if a pause ended it.
    fn scan(&mut self, engine: &mut dyn Engine, from: usize) -> Option<usize> {
        let frame = engine.vad_frame()?;
        let one_decode = self.cuts.whole && self.pcm.len() < engine.max_samples();
        let mut cut = None;
        for p in engine.vad_feed(&self.pcm[from..]) {
            self.frames_scored += 1;
            let frame_end = self.frames_scored * frame;
            if p >= SPEECH {
                self.last_speech_end = Some(frame_end);
                continue;
            }
            let Some(speech_end) = self.last_speech_end else { continue };
            if cut.is_none()
                && !one_decode
                && speech_end.saturating_sub(self.seg_start) >= self.cuts.min_segment
                && frame_end - speech_end >= self.cuts.pause
            {
                cut = Some((speech_end + CUT_PAD).min(self.pcm.len()));
            }
        }
        cut
    }

    /// Adds audio. True when a segment was decoded. A replayed take arrives in long chunks and is cut the same way.
    pub fn push(&mut self, engine: &mut dyn Engine, pcm: Vec<f32>) -> bool {
        let max = engine.max_samples();
        let mut decoded = false;
        for chunk in pcm.chunks(CHUNK) {
            let at = self.pcm.len();
            self.pcm.extend_from_slice(chunk);
            let cut = self.scan(engine, at).or_else(|| {
                let open = &self.pcm[self.seg_start..];
                (open.len() >= max).then(|| self.seg_start + quietest(&open[..max], max / 2))
            });
            if let Some(cut) = cut {
                self.decode_to(engine, cut);
                decoded = true;
            }
        }
        decoded
    }

    /// Decodes what is left and returns the whole text.
    pub fn finish(mut self, engine: &mut dyn Engine, received: Instant) -> Result<SttResult, Fault> {
        engine.vad_reset();
        let end = self.pcm.len();
        if end - self.seg_start >= MIN_DECODE {
            self.decode_to(engine, end);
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

/// Decodes `pcm`. Given a second of room noise the model may answer "Okay." or "Thank you.", so where the VAD heard no
/// `voice` the words must survive a second decode with silence after them. Whispers do, invented words do not.
fn decode_checked(
    engine: &mut dyn Engine,
    pcm: &[f32],
    opts: &SttOptions,
    timestamps: bool,
    voice: bool,
) -> Result<Decoded, Fault> {
    let d = engine.decode(pcm, opts, timestamps)?;
    if voice || d.text.trim().is_empty() {
        return Ok(d);
    }
    let room = engine.max_samples().saturating_sub(CHECK_SILENCE);
    let mut check = pcm[pcm.len().saturating_sub(room)..].to_vec();
    check.resize((check.len() + CHECK_SILENCE).max(CHECK_TOTAL), 0.0);
    match engine.decode(&check, opts, false) {
        Ok(c) if c.text.trim().is_empty() => {
            log::info!("stt-worker: no voice in {} ms and no words in a second look", ms(pcm.len()));
            Ok(Decoded::default())
        }
        Err(f) if f.gpu => Err(f),
        _ => Ok(d),
    }
}

/// Middle of the quietest 300 ms of `pcm` after `from`: where a cut is least likely to split a word.
fn quietest(pcm: &[f32], from: usize) -> usize {
    const STEP: usize = RATE / 50;
    const STEPS: usize = 15;
    let energy: Vec<f32> = pcm[from..].as_chunks::<STEP>().0.iter().map(|c| c.iter().map(|v| v * v).sum()).collect();
    let quiet = energy
        .windows(STEPS)
        .map(|w| w.iter().sum::<f32>())
        .enumerate()
        // The later of two equal ones: the longer segment has more context.
        .min_by(|(i, a), (j, b)| a.total_cmp(b).then(j.cmp(i)));
    quiet.map_or(pcm.len(), |(i, _)| from + (i + STEPS / 2) * STEP)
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
                let mut d = Dictation::new(s, opts, Cuts::default());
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

/// Groups speech spans into decode chunks no longer than `max` samples, splitting longer ones at their quietest point.
pub fn chunks(spans: &[(usize, usize)], pcm: &[f32], max: usize) -> Vec<(usize, usize)> {
    let (pad, total) = (RATE / 5, pcm.len());
    let mut out: Vec<(usize, usize)> = Vec::new();
    for &(s, e) in spans {
        let (s, e) = (s.saturating_sub(pad), (e + pad).min(total));
        let mut s = s;
        while e - s > max {
            let cut = s + quietest(&pcm[s..s + max], max / 2);
            out.push((s, cut));
            s = cut;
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
    let heard = engine.vad_spans(&pcm);
    let voice = heard.as_ref().is_none_or(|spans| !spans.is_empty());
    // A short file without a voice may be a whispered take. A long one is a silent meeting channel.
    let whole = opts.no_vad || (!voice && pcm.len() <= max);
    let plan = match heard {
        Some(spans) if !whole => chunks(&spans, &pcm, max),
        _ => chunks(&[(0, pcm.len())], &pcm, max),
    };
    let total: usize = plan.iter().map(|(s, e)| e - s).sum::<usize>().max(1);
    let mut done = 0;
    let mut segments = Vec::new();
    let mut language = None;
    progress(0.0);
    if plan.is_empty() {
        progress(1.0);
    }
    for (s, e) in plan {
        let d = decode_checked(engine, &pcm[s..e], opts, true, voice)?;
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
        /// Makes up a word for audio this short, as the real model does.
        invents_under: usize,
        decodes: Vec<usize>,
        pending: Vec<f32>,
    }

    impl Engine for Fake {
        fn load(&mut self, spec: &ModelSpec, _: &Path, _: ComputePref) -> Result<EngineInfo, Fault> {
            Ok(EngineInfo { model: spec.id.clone(), backend: "cpu".into(), load_ms: 0 })
        }
        fn decode(&mut self, pcm: &[f32], _: &SttOptions, _: bool) -> Result<Decoded, Fault> {
            self.decodes.push(pcm.len());
            let heard = pcm.iter().any(|v| *v != 0.0) || pcm.len() < self.invents_under;
            Ok(Decoded { text: if heard { format!("w{}", pcm.len()) } else { String::new() }, ..Default::default() })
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
        fn vad_spans(&mut self, pcm: &[f32]) -> Option<Vec<(usize, usize)>> {
            let voice = pcm.iter().any(|v| v.abs() > SPEECH_LEVEL);
            self.vad.then(|| if voice { vec![(0, pcm.len())] } else { vec![] })
        }
    }

    fn tone(ms: usize) -> Vec<f32> {
        vec![0.5; ms * RATE / 1000]
    }
    fn quiet(ms: usize) -> Vec<f32> {
        vec![0.0; ms * RATE / 1000]
    }

    fn take(engine: &mut Fake, cuts: Cuts, audio: &[f32], chunk: usize) -> SttResult {
        engine.decodes.clear();
        engine.vad_reset();
        let mut d = Dictation::new(SessionId(1), SttOptions::default(), cuts);
        for c in audio.chunks(chunk) {
            d.push(engine, c.to_vec());
        }
        d.finish(engine, Instant::now()).unwrap()
    }

    fn fake(vad: bool) -> Fake {
        Fake { vad, invents_under: 2 * RATE, decodes: vec![], pending: vec![] }
    }

    #[test]
    fn a_take_the_voice_gate_calls_silent_is_decoded_whole() {
        let mut e = fake(true);
        let whisper = vec![SPEECH_LEVEL / 2.0; 5 * RATE];
        assert_eq!(take(&mut e, Cuts::default(), &whisper, 1600).text, format!("w{}", 5 * RATE));
    }

    #[test]
    fn words_invented_for_an_empty_tap_are_dropped() {
        let mut e = fake(true);
        assert_eq!(take(&mut e, Cuts::default(), &quiet(900), 1600).text, "");
        assert_eq!(e.decodes, [900 * 16, 6_000 * 16], "asked again with silence after it");
        take(&mut e, Cuts::default(), &tone(900), 1600);
        assert_eq!(e.decodes.len(), 1, "a voice is never asked twice");

        let after_a_cut = [tone(27_000), quiet(400), tone(4_000), quiet(1_400)].concat();
        let cuts = Cuts { pause: RATE / 2, min_segment: RATE, whole: true };
        let r = take(&mut e, cuts, &after_a_cut, 1600);
        assert_eq!(r.segments.len(), 2, "nothing made up for the silence at the end: {:?}", r.segments);

        let mut no_vad = fake(false);
        assert_eq!(take(&mut no_vad, Cuts::default(), &tone(900), 1600).text, "w14400");
        assert_eq!(no_vad.decodes.len(), 1);
    }

    #[test]
    fn a_long_whisper_is_checked_within_the_model_limit() {
        let mut e = fake(true);
        let r = take(&mut e, Cuts::default(), &vec![SPEECH_LEVEL / 2.0; 40 * RATE], 1600);
        assert_eq!(r.segments.len(), 2);
        assert!(e.decodes.iter().all(|n| *n <= 28 * RATE), "{:?}", e.decodes);
    }

    #[test]
    fn a_file_without_a_voice_is_decoded_unless_it_is_long() {
        let dir = std::env::temp_dir().join(format!("vf-stt-whisper-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let text = |level: f32, seconds: usize, no_vad: bool| {
            let path = dir.join("a.wav");
            let spec = hound::WavSpec {
                channels: 1,
                sample_rate: 16_000,
                bits_per_sample: 32,
                sample_format: hound::SampleFormat::Float,
            };
            let mut w = hound::WavWriter::create(&path, spec).unwrap();
            (0..seconds * RATE).for_each(|_| w.write_sample(level).unwrap());
            w.finalize().unwrap();
            let opts = SttOptions { no_vad, ..Default::default() };
            transcribe_file(&mut fake(true), &path, Channel::Mono, &opts, &mut |_| {}).unwrap().text
        };
        for no_vad in [false, true] {
            assert_eq!(text(SPEECH_LEVEL / 2.0, 5, no_vad), "w80000", "a whispered take tried again");
            assert_eq!(text(0.0, 1, no_vad), "", "an empty one stays empty");
        }
        assert_eq!(text(SPEECH_LEVEL / 2.0, 60, false), "", "a silent meeting channel is not decoded");
        assert_eq!(text(SPEECH_LEVEL / 2.0, 60, true).split(' ').count(), 3, "a long whispered take is, in pieces");
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_take_that_fits_one_decode_is_never_cut() {
        let mut e = fake(true);
        let audio = [tone(9_000), quiet(2_000), tone(9_000), quiet(2_000), tone(800)].concat();
        let r = take(&mut e, Cuts::default(), &audio, 1600);
        assert_eq!(e.decodes, [audio.len()]);
        assert_eq!((r.segments.len(), r.timings.audio_ms), (1, 22_800));
    }

    #[test]
    fn a_long_take_is_cut_in_its_pauses_and_loses_nothing() {
        let mut e = fake(true);
        let cuts = Cuts { pause: 700 * RATE / 1000, min_segment: 8 * RATE, whole: true };
        // The first 28 s are cut at their quietest point, 20 s in. Then 3 s is too short a segment and 400 ms too
        // short a pause, so the next cut waits for the last one.
        let audio = [tone(20_000), quiet(400), tone(10_600), quiet(400), tone(4_600), quiet(1_000), tone(1_000)];
        let audio = audio.concat();
        for chunk in [1600, 512, 10 * RATE, audio.len()] {
            let r = take(&mut e, cuts, &audio, chunk);
            let ends: Vec<u64> = r.segments.iter().map(|s| s.end_ms).collect();
            assert_eq!(ends.len(), 3, "{ends:?}");
            assert!((20_100..20_400).contains(&ends[0]), "{ends:?}");
            assert!((36_000..36_300).contains(&ends[1]), "150 ms after the voice stopped: {ends:?}");
            assert_eq!(e.decodes.iter().sum::<usize>(), audio.len(), "chunks of {chunk}");
        }
    }

    #[test]
    fn speech_without_a_pause_is_cut_at_the_quietest_point() {
        for vad in [true, false] {
            let mut e = fake(vad);
            let dip = vec![0.2; 300 * RATE / 1000];
            let audio = [tone(17_000), dip, tone(20_000)].concat();
            let r = take(&mut e, Cuts::default(), &audio, 1600);
            assert_eq!(r.segments.len(), 2);
            assert!((17_100..17_200).contains(&r.segments[0].end_ms), "{:?}", r.segments);
        }
        // Even all the way through: the longest segment allowed, never past the end.
        let level = vec![0.5; 28 * RATE];
        assert!((27 * RATE..=28 * RATE).contains(&quietest(&level, 14 * RATE)));
        assert_eq!(quietest(&level[..100], 0), 100);
    }

    #[test]
    fn one_short_word_is_decoded_and_a_click_of_the_key_is_not() {
        let mut e = fake(true);
        take(&mut e, Cuts::default(), &tone(120), 1600);
        assert_eq!(e.decodes, [120 * RATE / 1000]);
        for nothing in [0, 1, 90] {
            assert_eq!(take(&mut e, Cuts::default(), &tone(nothing), 1600).text, "");
            assert!(e.decodes.is_empty());
        }
    }

    #[test]
    fn chunks_merge_close_spans_and_split_long_ones() {
        let r = RATE;
        assert_eq!(chunks(&[(r, 2 * r), (3 * r, 4 * r)], &tone(10_000), 28 * r), vec![(r - r / 5, 4 * r + r / 5)]);
        let audio = [tone(20_000), quiet(400), tone(39_600)].concat();
        let long = chunks(&[(0, 60 * r)], &audio, 28 * r);
        assert_eq!(long.len(), 3);
        assert!(long.iter().all(|(s, e)| e - s <= 28 * r));
        assert!(long.windows(2).all(|w| w[0].1 == w[1].0) && long[2].1 == 60 * r, "nothing lost: {long:?}");
        assert!((20 * r..20 * r + r / 2).contains(&long[0].1), "in the pause: {long:?}");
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
