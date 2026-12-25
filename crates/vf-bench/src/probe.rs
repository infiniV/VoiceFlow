//! Empty-output probe: random windows of known speech through one model, and what a retry would recover.
use crate::{Asr, RATE, ms, read};
use anyhow::Result;
use std::io::Write;
use std::path::Path;
use transcribe_cpp::{Model, TranscriptStyle, VadSession};
use vf_stt::worker::SPEECH;

/// Fewer words than this per second of detected speech counts as a lost transcript.
const SPARSE: f64 = 0.6;

pub struct Vad {
    session: VadSession,
    frame: usize,
}

impl Vad {
    pub fn new(model: &Model) -> Result<Vad> {
        Ok(Vad { frame: model.vad_info()?.frame_samples.max(1) as usize, session: model.vad_session()? })
    }

    fn scores(&mut self, pcm: &[f32]) -> Result<Vec<f32>> {
        self.session.stream_reset();
        Ok(self.session.stream_feed(pcm)?.probs)
    }

    /// Runs of frames the detector scores as speech, as sample ranges.
    pub fn speech(&mut self, pcm: &[f32]) -> Result<Vec<(usize, usize)>> {
        let mut out: Vec<(usize, usize)> = Vec::new();
        for (i, p) in self.scores(pcm)?.iter().enumerate() {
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

/// xorshift, so the windows are the same on every run and machine.
struct Rng(u64);

impl Rng {
    fn below(&mut self, n: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 % n.max(1) as u64) as usize
    }
}

/// Voices closer together than this are one part.
const PAUSE: usize = RATE / 2;
/// Audio kept on both sides of a part.
const PAD: usize = RATE / 5;

/// The clip as it is, however little speech is in it, and what each kind of second look gives when it comes back empty.
fn whole(id: &str, set: &str, x: &[f32], retry_all: bool, asr: &mut Asr, vad: &mut Vad) -> Result<serde_json::Value> {
    let speech = vad.speech(x)?;
    let base = asr.decode(x);
    let (mut retries, mut retries_ms) = (serde_json::Map::new(), serde_json::Map::new());
    let mut each = Vec::new();
    if !speech.is_empty() && (base.text.is_empty() || retry_all) {
        let mut parts: Vec<(usize, usize)> = Vec::new();
        for &(a, b) in &speech {
            match parts.last_mut() {
                Some(last) if a - last.1 < PAUSE => last.1 = b,
                _ => parts.push((a, b)),
            }
        }
        let silence = |n: usize| vec![0.0; n];
        let scores = vad.scores(x)?;
        for &(a, b) in &parts {
            let frames = &scores[a / vad.frame..b.div_ceil(vad.frame).min(scores.len())];
            let voiced = frames.iter().filter(|p| **p >= SPEECH).count() * vad.frame;
            let part = &x[a.saturating_sub(PAD)..(b + PAD).min(x.len())];
            let (alone, padded) = (asr.decode(part), asr.decode(&[part, &silence(RATE / 2)].concat()));
            each.push(serde_json::json!({
                "from_ms": ms(a), "to_ms": ms(b), "voiced_ms": ms(voiced), "text": alone.text, "ms": alone.ms,
                "text_500ms": padded.text, "ms_500ms": padded.ms,
                "peak": frames.iter().copied().fold(0.0, f32::max), "mean": frames.iter().sum::<f32>() / frames.len() as f32,
            }));
        }
        for p in &mut parts {
            *p = (p.0.saturating_sub(PAD), (p.1 + PAD).min(x.len()));
        }
        let (a, b) = (parts[0].0, parts[parts.len() - 1].1);
        let mut put = |k: &str, clips: Vec<Vec<f32>>| {
            let outs: Vec<_> = clips.iter().map(|c| asr.decode(c)).collect();
            let text = outs.iter().map(|o| o.text.as_str()).filter(|t| !t.is_empty()).collect::<Vec<_>>().join(" ");
            retries.insert(k.into(), text.into());
            retries_ms.insert(k.into(), outs.iter().map(|o| o.ms).sum::<f64>().into());
        };
        put("pad_1s", vec![[x, &silence(RATE)].concat()]);
        put("pad_3s", vec![[x, &silence(3 * RATE)].concat()]);
        put("lead_cut", vec![x[a..].to_vec()]);
        put("trim", vec![x[a..b].to_vec()]);
        put("parts", parts.iter().map(|&(a, b)| x[a..b].to_vec()).collect());
        put("joined", vec![parts.iter().map(|&(a, b)| &x[a..b]).collect::<Vec<_>>().concat()]);
        let keep = (asr.opts.transcript_style, asr.opts.language.clone());
        asr.opts.transcript_style = TranscriptStyle::Clean;
        let style = asr.decode(x);
        asr.opts.transcript_style = keep.0;
        asr.opts.language = Some("en".into());
        let lang = asr.decode(x);
        asr.opts.language = keep.1;
        for (k, o) in [("style_clean", style), ("lang_en", lang)] {
            retries.insert(k.into(), o.text.into());
            retries_ms.insert(k.into(), o.ms.into());
        }
    }
    Ok(serde_json::json!({
        "id": id, "set": set, "audio_ms": ms(x.len()), "speech_ms": ms(speech.iter().map(|(a, b)| b - a).sum()),
        "text": base.text, "ms": base.ms, "error": base.error, "retries": retries, "retries_ms": retries_ms,
        "parts": each,
    }))
}

pub fn run(
    clips: &[(&str, &str, &Path)],
    windows: usize,
    retry_all: bool,
    asr: &mut Asr,
    vad: &mut Vad,
    out: &mut impl Write,
) -> Result<()> {
    let mut rng = Rng(0x9E37_79B9_7F4A_7C15);
    for (id, set, audio) in clips {
        let pcm = read(audio)?;
        if windows == 0 {
            writeln!(out, "{}", whole(id, set, &pcm, retry_all, asr, vad)?)?;
            continue;
        }
        for w in 0..windows {
            let len = (2 * RATE + rng.below(33 * RATE)).min(pcm.len());
            let start = rng.below(pcm.len() - len + 1);
            let x = &pcm[start..start + len];
            let speech = vad.speech(x)?;
            let speech_ms = ms(speech.iter().map(|(a, b)| b - a).sum());
            if speech_ms < 1000 {
                continue;
            }
            let base = asr.decode(x);
            let words = base.text.split_whitespace().count();
            let sparse = (words as f64) < SPARSE * speech_ms as f64 / 1e3;
            let mut retries = serde_json::Map::new();
            if words == 0 || sparse || retry_all {
                let keep = (asr.opts.transcript_style, asr.opts.language.clone());
                let mut put = |k: &str, o: crate::Out| {
                    retries.insert(k.into(), o.text.into());
                };
                put("same", asr.decode(x));
                asr.opts.transcript_style = match keep.0 {
                    TranscriptStyle::Clean => TranscriptStyle::Verbatim,
                    _ => TranscriptStyle::Clean,
                };
                put("other_style", asr.decode(x));
                asr.opts.transcript_style = keep.0;
                asr.opts.language = if keep.1.is_some() { None } else { Some("en".into()) };
                put("other_lang", asr.decode(x));
                asr.opts.language = keep.1;
                let (a, b) =
                    (speech[0].0.saturating_sub(RATE / 5), (speech[speech.len() - 1].1 + RATE / 5).min(x.len()));
                put("vad_trim", asr.decode(&x[a..b]));
                put("pad_500ms", asr.decode(&[vec![0.0; RATE / 2], x.to_vec(), vec![0.0; RATE / 2]].concat()));
                put("half", {
                    let mid = x.len() / 2;
                    let (l, r) = (asr.decode(&x[..mid]), asr.decode(&x[mid..]));
                    crate::Out { text: format!("{} {}", l.text, r.text).trim().into(), ..l }
                });
            }
            let row = serde_json::json!({
                "id": id, "set": set, "window": w, "start_ms": ms(start), "audio_ms": ms(len), "speech_ms": speech_ms,
                "words": words, "sparse": sparse, "ms": base.ms, "text": base.text, "error": base.error, "retries": retries,
            });
            writeln!(out, "{row}")?;
        }
    }
    out.flush()?;
    Ok(())
}
