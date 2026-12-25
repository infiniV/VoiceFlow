//! [`Engine`] over transcribe.cpp, with Silero VAD loaded from the model's directory.
use crate::worker::{Decoded, Engine, Fault, RATE, SPAN_PAD, Stopper};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Instant;
use transcribe_cpp::{
    Backend, CancelToken, Model, ModelOptions, RunOptions, Session, TimestampKind, Transcript, VadOptions, VadSession,
    VadSessionOptions,
};
use vf_core::{ComputePref, EngineInfo, Language, ModelSpec, SttOptions};

/// The VAD model file the worker looks for next to the speech model (catalog id `silero-vad`).
pub const VAD_FILE: &str = "silero-vad-v6.2-F32.gguf";

#[derive(Default)]
pub struct TcEngine {
    asr: Option<(Model, Session, TimestampKind)>,
    vad: Option<(VadSession, usize)>,
    /// The file `vad` came from.
    vad_path: Option<PathBuf>,
    cancel: CancelToken,
    gpu: bool,
    max_samples: usize,
}

fn fault(e: transcribe_cpp::Error, gpu: bool) -> Fault {
    use transcribe_cpp::ErrorKind as K;
    let gpu_fault = gpu && matches!(e.kind(), K::Backend | K::OutOfMemory | K::Other);
    Fault { message: e.to_string(), gpu: gpu_fault }
}

/// `text` up to the first phrase that repeats four times in a row, with one copy of it. A decode only runs out of room
/// when it is caught in such a loop.
fn before_loop(text: &str) -> &str {
    const LONGEST: usize = 12;
    const TIMES: usize = 4;
    let bare = |w: &str| w.trim_matches(|c: char| !c.is_alphanumeric()).to_lowercase();
    let words: Vec<(usize, String)> =
        text.split_whitespace().map(|w| (w.as_ptr() as usize - text.as_ptr() as usize + w.len(), bare(w))).collect();
    for at in 0..words.len() {
        for len in 1..=LONGEST.min((words.len() - at) / TIMES) {
            if (at..at + len * (TIMES - 1)).all(|i| words[i].1 == words[i + len].1) {
                return text[..words[at + len - 1].0].trim_end_matches(|c: char| c == ',' || c.is_whitespace());
            }
        }
    }
    text
}

/// A decode that ran out of room or began to repeat itself still heard something: keep that text. Only a decode that
/// was cancelled, or that failed before the first word, is an error.
fn kept(r: Result<Transcript, transcribe_cpp::Error>) -> Result<Transcript, transcribe_cpp::Error> {
    use transcribe_cpp::Error as E;
    match r {
        Err(E::OutputTruncated { partial: Some(mut p), .. } | E::OutputRepetition { partial: Some(mut p), .. })
            if !p.text.trim().is_empty() =>
        {
            let all = p.text.len();
            p.text.truncate(before_loop(&p.text).len());
            log::warn!("stt-worker: the model stopped early; keeping {} of {all} characters", p.text.len());
            Ok(*p)
        }
        r => r,
    }
}

/// The VAD model in `dir`: the catalog file, else any `silero*` model.
pub fn find_vad(dir: &Path) -> Option<PathBuf> {
    let exact = dir.join(VAD_FILE);
    if exact.is_file() {
        return Some(exact);
    }
    std::fs::read_dir(dir).ok()?.flatten().map(|e| e.path()).find(|p| {
        let name = p.file_name().and_then(|n| n.to_str()).unwrap_or_default().to_ascii_lowercase();
        name.starts_with("silero") && (name.ends_with(".gguf") || name.ends_with(".bin"))
    })
}

/// `threads` 0 lets the library choose. Each call loads the model (1 MB) again: a stream on one blocks its other users.
fn open_vad(path: &Path, threads: i32) -> transcribe_cpp::Result<(VadSession, usize)> {
    let model = Model::load_with(path, &ModelOptions { backend: Backend::Cpu, ..Default::default() })?;
    Ok((
        model.vad_session_with(&VadSessionOptions { n_threads: threads })?,
        model.vad_info()?.frame_samples.max(1) as usize,
    ))
}

fn backend_name(model: &Model) -> (String, bool) {
    match model.device() {
        Ok(d) if d.kind != "cpu" && d.kind != "accel" => (format!("{}:{}", d.kind, d.description), true),
        _ => ("cpu".into(), false),
    }
}

impl Engine for TcEngine {
    fn load(&mut self, spec: &ModelSpec, path: &Path, compute: ComputePref) -> Result<EngineInfo, Fault> {
        let t = Instant::now();
        self.asr = None;
        (self.vad, self.vad_path) = (None, None);
        transcribe_cpp::init_backends_default().map_err(|e| fault(e, false))?;
        let backend = match compute {
            ComputePref::Cpu => Backend::Cpu,
            ComputePref::Auto | ComputePref::Gpu => Backend::Auto,
        };
        let wants_gpu = backend != Backend::Cpu;
        let model =
            Model::load_with(path, &ModelOptions { backend, ..Default::default() }).map_err(|e| fault(e, wants_gpu))?;
        let (name, gpu) = backend_name(&model);
        self.gpu = gpu;
        let caps = model.capabilities().map_err(|e| fault(e, gpu))?;
        let mut session = model.session().map_err(|e| fault(e, gpu))?;
        let limit = session.limits().map(|l| l.effective_max_audio_ms).unwrap_or(0);
        self.max_samples = match limit {
            l if l > 2_000 => ((l as usize - 1_000) * RATE / 1000).min(28 * RATE),
            _ => 28 * RATE,
        };
        if let Err(e) = session.run(&vec![0.0; RATE], &RunOptions::default()) {
            let f = fault(e, gpu);
            if f.gpu {
                return Err(f);
            }
        }
        session.set_cancel_token(&self.cancel);
        self.asr = Some((model, session, caps.max_timestamp_kind));

        match path.parent().and_then(find_vad) {
            Some(vad_path) => match open_vad(&vad_path, 0) {
                Ok(vad) => (self.vad, self.vad_path) = (Some(vad), Some(vad_path)),
                Err(e) => log::warn!("stt-worker: VAD {} unusable, decoding whole clips: {e}", vad_path.display()),
            },
            None => log::warn!("stt-worker: no VAD model next to {}, decoding whole clips", path.display()),
        }
        Ok(EngineInfo { model: spec.id.clone(), backend: name, load_ms: t.elapsed().as_millis() as u64 })
    }

    fn decode(&mut self, pcm: &[f32], opts: &SttOptions, timestamps: bool) -> Result<Decoded, Fault> {
        let gpu = self.gpu;
        let (_, session, max_ts) = self.asr.as_mut().ok_or_else(|| Fault::new("no model loaded"))?;
        let mut run = RunOptions {
            timestamps: if timestamps { *max_ts } else { TimestampKind::None },
            vocabulary: opts.vocabulary.clone(),
            ..Default::default()
        };
        if let Language::Code(c) = &opts.language {
            run.language = Some(c.clone());
        }
        let t = kept(session.run(pcm, &run)).map_err(|e| fault(e, gpu))?;
        Ok(Decoded {
            text: t.text,
            language: t.language,
            segments: t
                .segments
                .into_iter()
                .filter(|s| s.t1_ms > s.t0_ms)
                .map(|s| (s.t0_ms.max(0) as u64, s.t1_ms.max(0) as u64, s.text))
                .collect(),
        })
    }

    fn max_samples(&self) -> usize {
        self.max_samples
    }

    fn vad_frame(&self) -> Option<usize> {
        self.vad.as_ref().map(|(_, f)| *f)
    }

    fn vad_feed(&mut self, pcm: &[f32]) -> Vec<f32> {
        let Some((vad, _)) = self.vad.as_mut() else { return Vec::new() };
        match vad.stream_feed(pcm) {
            Ok(r) => r.probs,
            Err(e) => {
                log::warn!("stt-worker: vad feed: {e}");
                Vec::new()
            }
        }
    }

    fn vad_reset(&mut self) {
        if let Some((vad, _)) = self.vad.as_mut() {
            vad.stream_reset();
        }
    }

    fn vad_spans(&mut self, pcm: &[f32]) -> Option<Vec<(usize, usize)>> {
        let (vad, _) = self.vad.as_mut()?;
        let o =
            VadOptions { min_silence_ms: 500, speech_pad_ms: (SPAN_PAD * 1000 / RATE) as i32, ..Default::default() };
        match vad.run(pcm, &o) {
            Ok(r) => Some(
                r.segments.iter().map(|s| (s.start_sample.max(0) as usize, s.end_sample.max(0) as usize)).collect(),
            ),
            Err(e) => {
                log::warn!("stt-worker: vad run: {e}");
                None
            }
        }
    }

    fn listener(&self) -> Result<Option<Box<dyn Engine>>, Fault> {
        let Some(path) = &self.vad_path else { return Ok(None) };
        // One thread: it reads whole meetings while a take is decoded.
        let vad = open_vad(path, 1).map_err(|e| fault(e, false))?;
        Ok(Some(Box::new(TcEngine { vad: Some(vad), ..Default::default() })))
    }

    fn stopper(&self) -> Option<Stopper> {
        let cancel = self.cancel.clone();
        Some(Arc::new(move |stop| if stop { cancel.cancel() } else { cancel.reset() }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use transcribe_cpp::Error as E;

    #[test]
    fn a_loop_is_kept_once() {
        for (text, want) in [
            ("So, this is the, the, the, the, the, the,,,,, the,", "So, this is the"),
            ("Rename it. Thank you. Thank you. Thank you. Thank you. Thank", "Rename it. Thank you."),
            ("No, no, no, that is wrong.", "No, no, no, that is wrong."),
            ("run the test and run the test and run the build", "run the test and run the test and run the build"),
            ("naïve é é é é é", "naïve é"),
            ("", ""),
        ] {
            assert_eq!(before_loop(text), want);
        }
    }

    #[test]
    fn a_decode_that_was_cut_off_keeps_its_text() {
        let partial = |text: &str| Some(Box::new(Transcript { text: text.into(), ..Default::default() }));
        let message = || "cap reached".to_string();
        let text = |r| kept(r).map(|t| t.text).ok();
        for cut in [
            E::OutputTruncated { message: message(), partial: partial("rename the") },
            E::OutputRepetition { message: message(), partial: partial("rename the") },
        ] {
            assert_eq!(text(Err(cut)).as_deref(), Some("rename the"));
        }
        for lost in [
            E::OutputTruncated { message: message(), partial: None },
            E::OutputTruncated { message: message(), partial: partial(" ") },
            E::Aborted { message: message(), partial: partial("rename the") },
        ] {
            assert_eq!(text(Err(lost)), None);
        }
    }
}
