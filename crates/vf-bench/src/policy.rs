//! Segmentation policies, replayed on a virtual clock: audio arrives in 100 ms chunks at real time, a decode occupies
//! the worker for its measured duration, and the user releases the key when the clip ends.
use crate::{Asr, RATE};
use anyhow::{Result, anyhow};
use transcribe_cpp::{Model, VadSession};

const CHUNK: usize = RATE / 10;
const SPEECH: f32 = 0.5;
const PAD: usize = 150 * RATE / 1000;
const MIN_SPEECH: usize = 250 * RATE / 1000;

pub struct Vad {
    session: VadSession,
    frame: usize,
}

impl Vad {
    pub fn new(model: &Model) -> Result<Vad> {
        Ok(Vad { frame: model.vad_info()?.frame_samples.max(1) as usize, session: model.vad_session()? })
    }

    /// Runs of frames the detector scores as speech, as sample ranges.
    pub fn speech(&mut self, pcm: &[f32]) -> Result<Vec<(usize, usize)>> {
        self.session.stream_reset();
        let mut out: Vec<(usize, usize)> = Vec::new();
        for (i, p) in self.session.stream_feed(pcm)?.probs.iter().enumerate() {
            if *p >= SPEECH {
                let (a, b) = (i * self.frame, ((i + 1) * self.frame).min(pcm.len()));
                match out.last_mut() {
                    Some(last) if last.1 == a => last.1 = b,
                    _ => out.push((a, b)),
                }
            }
        }
        Ok(out)
    }
}

#[derive(Clone, Debug)]
pub struct Policy {
    /// Silence that commits a segment; `None` never commits on silence.
    cut: Option<usize>,
    /// Shortest segment a silence may commit.
    min_segment: usize,
    /// Silence after which the open segment is decoded ahead of time, without committing it.
    speculate: Option<usize>,
    /// Longest open segment. `hard` cuts there; otherwise at the quietest frame run of the last 8 s.
    max: usize,
    hard: bool,
    /// Skips decoding when the open segment holds less speech than `MIN_SPEECH`.
    gate: bool,
    /// Audio of the previous segment decoded again in front of each segment; the repeated words are merged away.
    overlap: usize,
}

pub struct Replay {
    pub text: String,
    pub latency_ms: f64,
    pub decode_ms: f64,
    pub decodes: usize,
    pub cuts: Vec<usize>,
    pub error: Option<String>,
}

fn samples(ms: usize) -> usize {
    ms * RATE / 1000
}

impl Policy {
    /// `worker` is today's `vf-stt::worker`; `full` decodes the whole clip at release; `raw` is `full` without the
    /// speech gate. Anything else is `key=value` pairs in ms: `cut=700,min=4000,spec=300,max=28000,overlap=0,hard=0`.
    pub fn parse(s: &str) -> Result<Policy> {
        let full =
            Policy { cut: None, min_segment: 0, speculate: None, max: usize::MAX, hard: false, gate: true, overlap: 0 };
        let mut p = match s {
            "worker" => {
                return Ok(Policy { cut: Some(samples(300)), min_segment: RATE, max: 28 * RATE, hard: true, ..full });
            }
            "full" => return Ok(full),
            "raw" => return Ok(Policy { gate: false, ..full }),
            _ => full,
        };
        for kv in s.split(',') {
            let (k, v) = kv.split_once('=').ok_or_else(|| anyhow!("bad policy part {kv}"))?;
            let v: usize = v.parse()?;
            match k {
                "cut" => p.cut = Some(samples(v)),
                "min" => p.min_segment = samples(v),
                "spec" => p.speculate = Some(samples(v)),
                "max" => p.max = samples(v),
                "overlap" => p.overlap = samples(v),
                "hard" => p.hard = v != 0,
                _ => return Err(anyhow!("unknown policy key {k}")),
            }
        }
        Ok(p)
    }

    pub fn replay(&self, asr: &mut Asr, vad: &mut Vad, pcm: &[f32]) -> Result<Replay> {
        let mut st = State { asr, pcm, busy_until: 0.0, decode_ms: 0.0, decodes: 0, error: None };
        let mut probs: Vec<f32> = Vec::new();
        let (mut seg, mut speech_end, mut speech, mut scored) = (0usize, None::<usize>, 0usize, 0usize);
        let mut ahead: Option<(usize, String)> = None; // speech end it covers, text
        let mut pieces: Vec<String> = Vec::new();
        let mut cuts = Vec::new();
        vad.session.stream_reset();
        let mut at = 0;
        while at < pcm.len() {
            let end = (at + CHUNK).min(pcm.len());
            let now = end as f64 * 1e3 / RATE as f64;
            probs.extend(vad.session.stream_feed(&pcm[at..end])?.probs);
            at = end;
            let mut cut = None;
            while scored < probs.len() {
                let frame_end = (scored + 1) * vad.frame;
                if probs[scored] >= SPEECH {
                    speech += vad.frame;
                    speech_end = Some(frame_end);
                } else if let (Some(se), Some(c)) = (speech_end, self.cut)
                    && cut.is_none()
                    && se.saturating_sub(seg) >= self.min_segment
                    && frame_end.saturating_sub(se) >= c
                {
                    cut = Some((se + PAD).min(end));
                    speech = 0;
                }
                scored += 1;
                if cut.is_some() {
                    break;
                }
            }
            if cut.is_none() && end - seg >= self.max {
                cut = Some(if self.hard { seg + self.max } else { quietest(&probs, vad.frame, seg, end) });
                speech = 0;
                speech_end = None;
                ahead = None;
            }
            if let Some(c) = cut {
                let text = match (ahead.take(), speech_end) {
                    (Some((covered, t)), Some(se)) if covered == se => t,
                    _ => st.decode(seg.saturating_sub(if seg > 0 { self.overlap } else { 0 }), c, now),
                };
                push(&mut pieces, text, self.overlap > 0);
                seg = c;
                cuts.push(c);
                speech_end = None;
                continue;
            }
            if let (Some(wait), Some(se)) = (self.speculate, speech_end)
                && speech >= MIN_SPEECH
                && scored * vad.frame >= se + wait
                && ahead.as_ref().is_none_or(|(covered, _)| *covered != se)
            {
                let from = seg.saturating_sub(if seg > 0 { self.overlap } else { 0 });
                ahead = Some((se, st.decode(from, (se + PAD).min(end), now)));
            }
        }
        let release = pcm.len() as f64 * 1e3 / RATE as f64;
        let tail = match (ahead, speech_end) {
            (Some((covered, t)), Some(se)) if covered == se => Some(t),
            _ if self.gate && speech < MIN_SPEECH => None,
            _ => {
                let from = seg.min(pcm.len().saturating_sub(RATE / 10));
                Some(st.decode(from.saturating_sub(if seg > 0 { self.overlap } else { 0 }), pcm.len(), release))
            }
        };
        if let Some(t) = tail {
            push(&mut pieces, t, self.overlap > 0);
        }
        Ok(Replay {
            text: pieces.join(" "),
            latency_ms: (st.busy_until - release).max(0.0),
            decode_ms: st.decode_ms,
            decodes: st.decodes,
            cuts,
            error: st.error,
        })
    }
}

struct State<'a> {
    asr: &'a mut Asr,
    pcm: &'a [f32],
    busy_until: f64,
    decode_ms: f64,
    decodes: usize,
    error: Option<String>,
}

impl State<'_> {
    fn decode(&mut self, from: usize, to: usize, now: f64) -> String {
        let o = self.asr.decode(&self.pcm[from..to]);
        self.busy_until = self.busy_until.max(now) + o.ms;
        self.decode_ms += o.ms;
        self.decodes += 1;
        if o.error.is_some() {
            self.error = o.error;
        }
        o.text
    }
}

/// Middle of the quietest 320 ms in the last 8 s of `seg..end`, by speech probability.
fn quietest(probs: &[f32], frame: usize, seg: usize, end: usize) -> usize {
    let n = (samples(320) / frame).max(1);
    let lo = (end.saturating_sub(8 * RATE)).max(seg + RATE) / frame;
    let hi = (end / frame).min(probs.len());
    (lo..hi.saturating_sub(n))
        .min_by(|&a, &b| {
            let s = |i: usize| probs[i..i + n].iter().sum::<f32>();
            s(a).total_cmp(&s(b))
        })
        .map_or(end, |i| (i + n / 2) * frame)
}

/// Appends a piece. With `merge`, drops its longest prefix that repeats the last words already held.
fn push(pieces: &mut Vec<String>, text: String, merge: bool) {
    if text.is_empty() {
        return;
    }
    let key = |w: &str| w.chars().filter(|c| c.is_alphanumeric()).flat_map(char::to_lowercase).collect::<String>();
    if merge && !pieces.is_empty() {
        let held = pieces.join(" ");
        let mut a: Vec<&str> = held.split_whitespace().collect();
        let b: Vec<&str> = text.split_whitespace().collect();
        // Best run of at least two equal words between the end of `a` and the start of `b`.
        let tail = a.len().saturating_sub(12);
        let mut best = (0, 0, 0);
        for i in tail..a.len() {
            for j in 0..b.len().min(12) {
                let n =
                    (0..).take_while(|&k| i + k < a.len() && j + k < b.len() && key(a[i + k]) == key(b[j + k])).count();
                if n > best.0 {
                    best = (n, i, j);
                }
            }
        }
        if best.0 >= 2 {
            a.truncate(best.1);
            a.extend(&b[best.2..]);
            let merged = a.join(" ");
            pieces.clear();
            pieces.push(merged);
            return;
        }
    }
    pieces.push(text);
}
