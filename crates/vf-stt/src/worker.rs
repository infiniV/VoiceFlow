//! What the `stt-worker` does with audio: a long take is cut at its pauses, a meeting into chunks. `serve.rs` decides
//! what comes first.
use crate::preview::{Pace, Preview};
use std::path::Path;
use std::sync::Arc;
use std::sync::mpsc::{RecvTimeoutError, channel};
use std::time::{Duration, Instant};
use vf_core::{
    Channel, ComputePref, EngineInfo, ModelSpec, Piece, SessionId, SttOptions, SttResult, SttTimings, TimedText,
};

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

/// `true` stops the decode that is running, from any thread; `false` allows the next one.
pub type Stopper = Arc<dyn Fn(bool) + Send + Sync>;

pub trait Engine: Send {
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
    /// Speech spans `(start, end)` in samples over a whole clip, each with `SPAN_PAD` at both ends. `None` without VAD.
    fn vad_spans(&mut self, pcm: &[f32]) -> Option<Vec<(usize, usize)>>;
    /// An engine that only has the VAD, for a file beside the take that uses this one. `None` when there is no VAD.
    fn listener(&self) -> Result<Option<Box<dyn Engine>>, Fault> {
        Ok(None)
    }
    fn stopper(&self) -> Option<Stopper> {
        None
    }
}

/// The model of one engine with the ear of another.
struct Pair<'a> {
    model: &'a mut dyn Engine,
    ear: Option<&'a mut Box<dyn Engine>>,
}

impl Engine for Pair<'_> {
    fn load(&mut self, spec: &ModelSpec, path: &Path, compute: ComputePref) -> Result<EngineInfo, Fault> {
        self.model.load(spec, path, compute)
    }
    fn decode(&mut self, pcm: &[f32], opts: &SttOptions, timestamps: bool) -> Result<Decoded, Fault> {
        self.model.decode(pcm, opts, timestamps)
    }
    fn max_samples(&self) -> usize {
        self.model.max_samples()
    }
    fn vad_frame(&self) -> Option<usize> {
        self.ear.as_ref()?.vad_frame()
    }
    fn vad_feed(&mut self, pcm: &[f32]) -> Vec<f32> {
        self.ear.as_mut().map_or_else(Vec::new, |e| e.vad_feed(pcm))
    }
    fn vad_reset(&mut self) {
        if let Some(e) = &mut self.ear {
            e.vad_reset();
        }
    }
    fn vad_spans(&mut self, pcm: &[f32]) -> Option<Vec<(usize, usize)>> {
        self.ear.as_mut()?.vad_spans(pcm)
    }
    fn stopper(&self) -> Option<Stopper> {
        self.model.stopper()
    }
}

/// Speech probability from which a VAD frame counts as a voice.
pub const SPEECH: f32 = 0.5;
/// What [`Engine::vad_spans`] adds to both ends of a voice.
pub const SPAN_PAD: usize = RATE / 10;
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

/// The model has an answer for "nobody speaks", and gives it for a few words with much quiet around them too. So where the
/// VAD heard a voice and the model no words, each part of it is decoded alone, without that quiet. Noise that passes for
/// a voice makes the model invent words then. It is short, and what is invented is gone with `PART_SILENCE` after it.
/// Measured on 142 lost takes and 2,237 clips without a word: docs/v2/evidence/speech.md.
const PART_VOICE: usize = 300 * RATE / 1000;
const PART_SILENCE: usize = RATE / 2;
/// Quiet that ends a part, and what is kept of it on both sides.
const PART_PAUSE: usize = RATE / 2;
const PART_PAD: usize = RATE / 5;
/// Shorter audio has not enough quiet in it to drown a word: there the model is right that nobody speaks.
const LOOK_FROM: usize = 5 * RATE / 2;
/// The longest second look. A take that needs more says that it was not understood.
const LOOK_LIMIT: Duration = Duration::from_secs(3);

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

/// Where somebody speaks: its first and last sample, and how much between them the VAD calls a voice.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Voice {
    start: usize,
    end: usize,
    voiced: usize,
}

/// Adds a voice that comes after the others.
fn hear(voices: &mut Vec<Voice>, start: usize, end: usize) {
    match voices.last_mut() {
        Some(v) if start.saturating_sub(v.end) < PART_PAUSE => (v.end, v.voiced) = (end, v.voiced + end - start),
        _ => voices.push(Voice { start, end, voiced: end - start }),
    }
}

/// What to decode alone of `start..end`, relative to it. Nothing if there is no use in it.
fn parts(voices: &[Voice], start: usize, end: usize) -> Vec<(usize, usize)> {
    if end.saturating_sub(start) < LOOK_FROM {
        return Vec::new();
    }
    let inside = voices.iter().filter(|v| v.voiced >= PART_VOICE && v.start < end && v.end > start);
    inside.map(|v| (v.start.saturating_sub(PART_PAD).max(start) - start, (v.end + PART_PAD).min(end) - start)).collect()
}

/// A segment in which a voice was heard and no words were found, with its parts.
struct Missed {
    start: usize,
    end: usize,
    parts: Vec<(usize, usize)>,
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
    /// The voices since the start of the open segment.
    voices: Vec<Voice>,
    missed: Vec<Missed>,
    pieces: Vec<TimedText>,
    language: Option<String>,
    decode_ms: u64,
    fault: Option<Fault>,
    preview: Option<Box<Preview>>,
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
            voices: Vec::new(),
            missed: Vec::new(),
            pieces: Vec::new(),
            language: None,
            decode_ms: 0,
            fault: None,
            preview: None,
        }
    }

    /// Lets [`Dictation::preview`] find words for the pill. Without a voice gate silence can't be told from speech, and
    /// the model makes up words for silence.
    pub fn with_preview(mut self, engine: &dyn Engine, pace: Pace) -> Dictation {
        self.preview = engine.vad_frame().map(|frame| Box::new(Preview::new(pace, frame)));
        self
    }

    /// The key came up: nobody looks at the pill for words any more.
    pub fn hush(&mut self) {
        if let Some(p) = self.preview.take() {
            log::info!("stt-worker: {}", p.report());
        }
    }

    pub fn pace(&self) -> Option<Pace> {
        self.preview.as_ref().map(|p| p.pace())
    }

    /// True when it is time for [`Dictation::preview`]. The take is `now` old.
    pub fn wants_preview(&self, now: Duration) -> bool {
        self.preview.as_ref().is_some_and(|p| p.due(now, self.pcm.len(), |r| r.end).is_some())
    }

    /// Decodes the last few seconds for the pill and returns the words to add there. The take does not notice. `stopped`
    /// is asked right after the decode, as in [`Pages::step`], and `clock` says how old the take is.
    pub fn preview(
        &mut self,
        engine: &mut dyn Engine,
        clock: impl Fn() -> Duration,
        stopped: impl FnOnce() -> bool,
    ) -> String {
        let Some(preview) = &mut self.preview else { return String::new() };
        let (pcm, began) = (&self.pcm, clock());
        let middle = |r: std::ops::Range<usize>| r.start + quietest(&pcm[r.clone()], r.len() / 2);
        let Some(look) = preview.due(began, pcm.len(), middle) else { return String::new() };
        let heard = engine.decode(&pcm[look.audio.clone()], &self.opts, false);
        let now = clock();
        match heard {
            _ if stopped() => preview.stopped(now),
            Ok(d) => return preview.answer(look, &d.text, now.saturating_sub(began), now),
            Err(f) => {
                log::warn!("stt-worker: no words for the pill in this take: {}", f.message);
                preview.failed();
            }
        }
        String::new()
    }

    pub(crate) fn id(&self) -> SessionId {
        self.s
    }

    pub(crate) fn text(&self) -> String {
        join(self.pieces.iter().map(|p| p.text.as_str()))
    }

    /// Decodes the open segment up to `end` and starts the next one there.
    fn decode_to(&mut self, engine: &mut dyn Engine, end: usize) {
        let start = std::mem::replace(&mut self.seg_start, end);
        let voice = self.last_speech_end.take().is_some() || engine.vad_frame().is_none();
        let parts = parts(&self.voices, start, end);
        self.voices.retain(|v| v.end > end);
        if end <= start || self.fault.is_some() {
            return;
        }
        let t = Instant::now();
        match decode_checked(engine, &self.pcm[start..end], &self.opts, false, voice) {
            Ok(d) => {
                if d.text.trim().is_empty() && !parts.is_empty() {
                    self.missed.push(Missed { start, end, parts });
                } else {
                    self.add(start, end, d);
                }
            }
            Err(f) => self.fault = Some(f),
        }
        self.decode_ms += t.elapsed().as_millis() as u64;
    }

    fn add(&mut self, start: usize, end: usize, d: Decoded) {
        if self.language.is_none() {
            self.language = d.language;
        }
        let text = d.text.trim().to_string();
        if !text.is_empty() {
            let at = self.pieces.partition_point(|p| p.start_ms < ms(start));
            self.pieces.insert(at, TimedText { start_ms: ms(start), end_ms: ms(end), text });
        }
    }

    /// True while there is something for [`Dictation::look_again`].
    pub fn missed(&self) -> bool {
        self.fault.is_none() && !self.missed.is_empty()
    }

    /// Looks once more for the words of one segment that has a voice and no words. `stopped` is asked right after, as in
    /// [`Pages::step`]: if it says yes the look counts for nothing and is still to do.
    pub fn look_again(&mut self, engine: &mut dyn Engine, stopped: impl FnOnce() -> bool) {
        let Some(m) = self.missed.first() else { return };
        let t = Instant::now();
        let found = second_look(engine, &self.pcm[m.start..m.end], &self.opts, false, &m.parts, LOOK_LIMIT);
        if stopped() {
            return;
        }
        let m = self.missed.remove(0);
        match found {
            Ok(d) => self.add(m.start, m.end, d),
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
            if let Some(preview) = &mut self.preview {
                preview.frame(frame_end, p >= SPEECH);
            }
            if p >= SPEECH {
                hear(&mut self.voices, frame_end - frame, frame_end);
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

    /// Decodes what is left. Then come the looks at what was missed, and [`Dictation::result`].
    pub fn close(&mut self, engine: &mut dyn Engine) {
        engine.vad_reset();
        let end = self.pcm.len();
        if end - self.seg_start >= MIN_DECODE {
            self.decode_to(engine, end);
        }
    }

    /// Decodes what is left and returns the whole text.
    pub fn finish(mut self, engine: &mut dyn Engine, received: Instant) -> Result<SttResult, Fault> {
        self.close(engine);
        while self.missed() {
            self.look_again(engine, || false);
        }
        self.result(received)
    }

    /// The whole text, once nothing is left to decode.
    pub fn result(mut self, received: Instant) -> Result<SttResult, Fault> {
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

/// Runs `work`, whose decodes `stop` can stop, for no longer than `limit`. True when it took longer.
fn within<T>(limit: Duration, stop: Option<Stopper>, work: impl FnOnce() -> T) -> (T, bool) {
    let Some(stop) = stop else { return (work(), false) };
    let (done, wait) = channel::<()>();
    std::thread::scope(|s| {
        let pull = stop.clone();
        let timer = s.spawn(move || {
            let late = wait.recv_timeout(limit) == Err(RecvTimeoutError::Timeout);
            if late {
                pull(true);
            }
            late
        });
        let out = work();
        drop(done);
        let late = timer.join().unwrap_or(false);
        if late {
            stop(false);
        }
        (out, late)
    })
}

/// The words of `parts` of `pcm`, each decoded alone with a little silence after it. If one can't be decoded, or the
/// `limit` is over first, there are none: half a text looks like a whole one.
fn second_look(
    engine: &mut dyn Engine,
    pcm: &[f32],
    opts: &SttOptions,
    timestamps: bool,
    parts: &[(usize, usize)],
    limit: Duration,
) -> Result<Decoded, Fault> {
    let began = Instant::now();
    let max = engine.max_samples();
    let (mut found, mut left) = (Decoded::default(), parts.len());
    let (looked, late) = within(limit, engine.stopper(), || {
        for &(start, end) in parts {
            if began.elapsed() >= limit {
                break;
            }
            let mut part = pcm[start..end].to_vec();
            part.resize((part.len() + PART_SILENCE).min(max).max(part.len()), 0.0);
            let d = match engine.decode(&part, opts, timestamps) {
                Ok(d) => d,
                Err(f) if f.gpu => return Err(f),
                // Most likely it was stopped.
                Err(f) => {
                    log::info!("stt-worker: a second look ended: {}", f.message);
                    break;
                }
            };
            left -= 1;
            if d.text.trim().is_empty() {
                continue;
            }
            let len = ms(end - start);
            let timed = if d.segments.is_empty() { vec![(0, len, d.text.clone())] } else { d.segments };
            found
                .segments
                .extend(timed.into_iter().map(|(a, b, t)| (ms(start) + a.min(len), ms(start) + b.min(len), t)));
            found.text = join([found.text.as_str(), &d.text].into_iter());
            found.language = found.language.take().or(d.language);
        }
        Ok(())
    });
    looked?;
    if late || left > 0 {
        log::warn!(
            "stt-worker: a second look at {} parts did not end, {} ms",
            parts.len(),
            began.elapsed().as_millis()
        );
        return Ok(Decoded::default());
    }
    log::info!(
        "stt-worker: a voice and no words in {} ms; {} characters in a second look at {} parts, {} ms",
        ms(pcm.len()),
        found.text.len(),
        parts.len(),
        began.elapsed().as_millis()
    );
    Ok(found)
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

/// One side of a meeting, decoded one chunk at a time.
pub struct Pages {
    pcm: Vec<f32>,
    plan: Vec<(usize, usize)>,
    next: usize,
    /// Where somebody speaks. `None` without a VAD.
    voices: Option<Vec<Voice>>,
    language: Option<String>,
    decode_ms: u64,
}

impl Pages {
    /// Reads the file and finds the speech in it. The same file always gives the same chunks, so `from` takes up where
    /// an earlier run stopped.
    pub fn new(
        wav: &Path,
        ch: Channel,
        from: u64,
        max: usize,
        ear: Option<&mut Box<dyn Engine>>,
    ) -> Result<Pages, Fault> {
        let pcm = read_wav(wav, ch)?;
        let heard = ear.and_then(|e| e.vad_spans(&pcm));
        let voice = heard.as_ref().is_none_or(|spans| !spans.is_empty());
        let voices = heard.as_ref().map(|spans| {
            let mut voices = Vec::new();
            for &(start, end) in spans {
                let start = if start == 0 { 0 } else { start + SPAN_PAD };
                let end = if end >= pcm.len() { end } else { end.saturating_sub(SPAN_PAD) };
                hear(&mut voices, start, end.max(start));
            }
            voices
        });
        // A short file without a voice may be a whisper. A long one is a silent meeting channel.
        let whole = !voice && pcm.len() <= max;
        let plan = match heard {
            Some(spans) if !whole => chunks(&spans, &pcm, max),
            _ => chunks(&[(0, pcm.len())], &pcm, max),
        };
        let next = plan.partition_point(|(_, e)| *e as u64 <= from);
        Ok(Pages { pcm, plan, next, voices, language: None, decode_ms: 0 })
    }

    pub fn is_done(&self) -> bool {
        self.next == self.plan.len()
    }

    /// How far it is, with the text of the last chunk.
    pub fn piece(&self, segments: Vec<TimedText>) -> Piece {
        let len = |plan: &[(usize, usize)]| plan.iter().map(|(s, e)| e - s).sum::<usize>();
        let progress = match len(&self.plan) {
            0 => 1.0,
            all => len(&self.plan[..self.next]) as f32 / all as f32,
        };
        let upto = match self.next.checked_sub(1) {
            _ if self.is_done() => self.pcm.len(),
            Some(last) => self.plan[last].1,
            None => 0,
        };
        Piece { upto: upto as u64, progress, segments }
    }

    /// Decodes the next chunk. `stopped` is asked right after the decode: if it says yes nothing counts, and the same
    /// chunk is still the next one. A stopped decode can look like one that heard nothing.
    pub fn step(
        &mut self,
        engine: &mut dyn Engine,
        opts: &SttOptions,
        stopped: impl FnOnce() -> bool,
    ) -> Result<Option<Piece>, Fault> {
        let Some(&(s, e)) = self.plan.get(self.next) else { return Ok(None) };
        let t = Instant::now();
        let voice = self.voices.as_ref().is_none_or(|v| !v.is_empty());
        let mut d = decode_checked(engine, &self.pcm[s..e], opts, true, voice);
        let parts = parts(self.voices.as_deref().unwrap_or_default(), s, e);
        if !parts.is_empty() && d.as_ref().is_ok_and(|d| d.text.trim().is_empty()) {
            d = second_look(engine, &self.pcm[s..e], opts, true, &parts, LOOK_LIMIT);
        }
        if stopped() {
            return Ok(None);
        }
        let d = d?;
        self.decode_ms += t.elapsed().as_millis() as u64;
        self.next += 1;
        if self.language.is_none() {
            self.language = d.language;
        }
        let timed = if d.segments.is_empty() { vec![(0, ms(e) - ms(s), d.text)] } else { d.segments };
        let said = timed.into_iter().map(|(a, b, text)| TimedText {
            start_ms: ms(s) + a,
            end_ms: ms(s) + b,
            text: text.trim().to_string(),
        });
        Ok(Some(self.piece(said.filter(|t| !t.text.is_empty()).collect())))
    }

    /// What the pieces do not say.
    pub fn result(&mut self) -> SttResult {
        SttResult {
            text: String::new(),
            language: self.language.take(),
            segments: Vec::new(),
            timings: SttTimings { audio_ms: ms(self.pcm.len()), decode_ms: self.decode_ms, tail_ms: 0 },
        }
    }
}

/// The recording of a take, decoded by the same code and cut at the same places as when it is recorded.
pub struct Replay {
    pcm: Vec<f32>,
    at: usize,
    closed: bool,
    ear: Option<Box<dyn Engine>>,
    take: Dictation,
}

impl Replay {
    pub fn new(wav: &Path, opts: SttOptions, ear: Option<Box<dyn Engine>>) -> Result<Replay, Fault> {
        let pcm = read_wav(wav, Channel::Mono)?;
        Ok(Replay { pcm, at: 0, closed: false, ear, take: Dictation::new(SessionId(0), opts, Cuts::default()) })
    }

    pub fn progress(&self) -> f32 {
        self.at as f32 / self.pcm.len().max(1) as f32
    }

    /// Goes on until one segment is decoded. False when only [`Replay::result`] is left. While [`Replay::missed`] says
    /// yes, [`Replay::look_again`] comes first.
    pub fn step(&mut self, engine: &mut dyn Engine) -> bool {
        let mut engine = Pair { model: engine, ear: self.ear.as_mut() };
        while self.at < self.pcm.len() {
            let end = (self.at + CHUNK).min(self.pcm.len());
            let decoded = self.take.push(&mut engine, self.pcm[self.at..end].to_vec());
            self.at = end;
            if decoded {
                return true;
            }
        }
        if !std::mem::replace(&mut self.closed, true) {
            self.take.close(&mut engine);
            return true;
        }
        false
    }

    pub fn missed(&self) -> bool {
        self.take.missed()
    }

    /// `look` gets the take and its engine, and answers whether nothing is left to do.
    pub fn look_again(
        &mut self,
        engine: &mut dyn Engine,
        look: impl FnOnce(&mut Dictation, &mut dyn Engine) -> bool,
    ) -> bool {
        look(&mut self.take, &mut Pair { model: engine, ear: self.ear.as_mut() })
    }

    pub fn result(self) -> Result<SttResult, Fault> {
        self.take.result(Instant::now())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicBool, Ordering};

    const SPEECH_LEVEL: f32 = 0.1;

    struct Fake {
        vad: bool,
        /// Makes up a word for audio this short, as the real model does.
        invents_under: usize,
        /// Hears nothing when less than a third of the audio is a voice, as the real model may.
        drowns: bool,
        /// The second decode and all after it do not end until this stops them.
        sticks: Option<Arc<AtomicBool>>,
        decodes: Vec<usize>,
        pending: Vec<f32>,
    }

    impl Engine for Fake {
        fn load(&mut self, spec: &ModelSpec, _: &Path, _: ComputePref) -> Result<EngineInfo, Fault> {
            Ok(EngineInfo { model: spec.id.clone(), backend: "cpu".into(), load_ms: 0 })
        }
        fn decode(&mut self, pcm: &[f32], _: &SttOptions, _: bool) -> Result<Decoded, Fault> {
            self.decodes.push(pcm.len());
            if let Some(stop) = self.sticks.as_ref().filter(|_| self.decodes.len() > 1) {
                while !stop.load(Ordering::SeqCst) {
                    std::thread::sleep(Duration::from_millis(1));
                }
                return Err(Fault::new("stopped"));
            }
            let voice = pcm.iter().filter(|v| v.abs() > SPEECH_LEVEL).count();
            let heard = pcm.iter().any(|v| *v != 0.0) || pcm.len() < self.invents_under;
            let heard = heard && !(self.drowns && voice * 3 < pcm.len());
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
            let mut spans: Vec<(usize, usize)> = Vec::new();
            for (at, _) in pcm.iter().enumerate().filter(|(_, v)| v.abs() > SPEECH_LEVEL) {
                match spans.last_mut() {
                    Some(last) if at - last.1 < RATE / 2 => last.1 = at + 1,
                    _ => spans.push((at, at + 1)),
                }
            }
            for s in &mut spans {
                *s = (s.0.saturating_sub(SPAN_PAD), (s.1 + SPAN_PAD).min(pcm.len()));
            }
            self.vad.then_some(spans)
        }
        fn stopper(&self) -> Option<Stopper> {
            let stop = self.sticks.clone()?;
            Some(Arc::new(move |on| stop.store(on, Ordering::SeqCst)))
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
        Fake { vad, invents_under: 2 * RATE, drowns: false, sticks: None, decodes: vec![], pending: vec![] }
    }

    /// Two short phrases with much quiet around them: the shape of a take that came back without a word.
    fn drowned() -> Vec<f32> {
        [quiet(1_500), tone(900), quiet(1_200), tone(700), quiet(2_400)].concat()
    }

    #[test]
    fn words_that_the_quiet_around_them_drowns_are_found() {
        let (dir, mut e) = (folder("drowned"), Fake { drowns: true, ..fake(true) });
        let words = |text: &str| text.split_whitespace().count();
        let live = take(&mut e, Cuts::default(), &drowned(), 1600);
        assert_eq!(words(&live.text), 2, "each phrase on its own: {:?}", e.decodes);
        assert_eq!((e.decodes.len(), live.segments.len()), (3, 1), "one more decode for each phrase");

        let wav = dir.join("a.wav");
        write(&wav, &drowned());
        let again = Replay::new(&wav, SttOptions::default(), Some(Box::new(fake(true)))).unwrap();
        assert_eq!(whole(again, &mut e).segments, live.segments, "from history");

        // In a meeting the quiet at both ends is not decoded, the one between is.
        write(&wav, &[tone(400), quiet(1_900), tone(400)].concat());
        let said: Vec<TimedText> = pages(&mut e, &wav, 0).into_iter().flat_map(|p| p.segments).collect();
        assert_eq!(said.len(), 2, "{said:?}");
        assert!(said[1].start_ms >= 2_000 && said[1].end_ms <= 2_700, "at its own time: {said:?}");
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn the_last_word_of_a_long_take_is_not_drowned_either() {
        let mut e = Fake { drowns: true, ..fake(true) };
        let audio = [tone(37_000), quiet(2_000), tone(500), quiet(1_500)].concat();
        let r = take(&mut e, Cuts::default(), &audio, 1600);
        let last = r.segments.last().unwrap();
        assert!(last.end_ms == 41_000 && r.segments.len() == 3, "{:?}", r.segments);
    }

    #[test]
    fn a_second_look_has_a_time_limit() {
        let stop = Arc::new(AtomicBool::new(false));
        let mut e = Fake { drowns: true, sticks: Some(stop.clone()), ..fake(true) };
        let (audio, opts) = (drowned(), SttOptions::default());
        e.decode(&audio, &opts, false).unwrap();
        let (parts, t) = ([(20_000, 40_000), (50_000, 60_000)], Instant::now());
        let d = second_look(&mut e, &audio, &opts, false, &parts, Duration::from_millis(50)).unwrap();
        assert_eq!((d, e.decodes.len()), (Decoded::default(), 2), "the first part took all the time");
        assert!((50..1_000).contains(&t.elapsed().as_millis()), "{:?}", t.elapsed());
        assert!(!stop.load(Ordering::SeqCst), "the next decode may run");
        assert!(LOOK_LIMIT < crate::Limits::default().decode, "the worker is not taken for a stuck one");
    }

    #[test]
    fn a_click_is_not_worth_a_second_look() {
        let mut e = Fake { drowns: true, ..fake(true) };
        let clicks = [quiet(1_000), tone(150), quiet(900), tone(100), quiet(1_000)].concat();
        assert_eq!(take(&mut e, Cuts::default(), &clicks, 1600).text, "");
        assert_eq!(e.decodes.len(), 1, "a click in the quiet became a word: {:?}", e.decodes);
        let tap = [quiet(900), tone(400), quiet(1_000)].concat();
        assert_eq!(take(&mut e, Cuts::default(), &tap, 1600).text, "", "nor a noise in a short tap: {:?}", e.decodes);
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

    fn pages(e: &mut Fake, wav: &Path, from: u64) -> Vec<Piece> {
        let mut ear: Box<dyn Engine> = Box::new(fake(e.vad));
        let mut p = Pages::new(wav, Channel::Mono, from, e.max_samples(), Some(&mut ear)).unwrap();
        let mut out = vec![p.piece(vec![])];
        while !p.is_done() {
            out.extend(p.step(e, &SttOptions::default(), || false).unwrap());
        }
        out
    }

    fn whole(mut replay: Replay, e: &mut Fake) -> SttResult {
        loop {
            while replay.missed() {
                replay.look_again(e, |take, engine| {
                    take.look_again(engine, || false);
                    true
                });
            }
            if !replay.step(e) {
                return replay.result().unwrap();
            }
        }
    }

    fn write(path: &Path, audio: &[f32]) {
        let (channels, sample_rate) = (1, 16_000);
        let sample_format = hound::SampleFormat::Float;
        let spec = hound::WavSpec { channels, sample_rate, bits_per_sample: 32, sample_format };
        let mut w = hound::WavWriter::create(path, spec).unwrap();
        audio.iter().for_each(|v| w.write_sample(*v).unwrap());
        w.finalize().unwrap();
    }

    fn folder(name: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!("vf-stt-{name}-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn a_meeting_goes_on_from_any_piece_and_says_the_same() {
        let (dir, mut e) = (folder("pages"), fake(true));
        let wav = dir.join("a.wav");
        write(&wav, &[tone(20_000), quiet(400), tone(50_000)].concat());
        let all = pages(&mut e, &wav, 0);
        assert_eq!((all[0].upto, all[0].progress), (0, 0.0));
        assert!(all.len() >= 4, "{all:?}");
        for (i, p) in all.iter().enumerate() {
            assert_eq!(pages(&mut e, &wav, p.upto)[1..], all[i + 1..], "from {}", p.upto);
        }
        let last = all.last().unwrap();
        assert_eq!((last.upto, last.progress), (70_400 * 16, 1.0));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_take_from_its_file_is_the_take_that_was_recorded() {
        let (dir, mut e) = (folder("replay"), fake(true));
        let wav = dir.join("a.wav");
        let whisper = |seconds: usize| vec![SPEECH_LEVEL / 2.0; seconds * RATE];
        let long = [tone(20_000), quiet(400), tone(10_600), quiet(1_000), tone(1_000)].concat();
        for audio in [tone(900), quiet(900), whisper(5), whisper(40), long, vec![]] {
            let live = take(&mut e, Cuts::default(), &audio, 1600);
            let decodes = std::mem::take(&mut e.decodes);
            write(&wav, &audio);
            // Another take is under way on the same engine: its own VAD stream must not notice.
            e.vad_feed(&tone(10));
            let before = e.pending.clone();
            let r = Replay::new(&wav, SttOptions::default(), Some(Box::new(fake(true)))).unwrap();
            let again = whole(r, &mut e);
            assert_eq!((again.text, again.segments), (live.text, live.segments));
            assert_eq!((&e.decodes, &e.pending), (&decodes, &before));
        }
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_file_without_a_voice_is_decoded_unless_it_is_long() {
        let dir = folder("whisper");
        let wav = dir.join("a.wav");
        let text = |level: f32, seconds: usize| {
            write(&wav, &vec![level; seconds * RATE]);
            let pieces = pages(&mut fake(true), &wav, 0);
            join(pieces.iter().flat_map(|p| &p.segments).map(|t| t.text.as_str()))
        };
        assert_eq!(text(SPEECH_LEVEL / 2.0, 5), "w80000", "a whisper");
        assert_eq!(text(0.0, 1), "", "an empty one stays empty");
        assert_eq!(text(SPEECH_LEVEL / 2.0, 60), "", "a silent meeting channel is not decoded");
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
