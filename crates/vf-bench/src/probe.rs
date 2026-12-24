//! Empty-output probe: random windows of known speech through one model, and what a retry would recover.
use crate::{Asr, RATE, ms, policy::Vad, read};
use anyhow::Result;
use std::io::Write;
use std::path::Path;
use transcribe_cpp::TranscriptStyle;

/// Fewer words than this per second of detected speech counts as a lost transcript.
const SPARSE: f64 = 0.6;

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
