//! `voiceflow transcribe <file>`: headless decode + transcribe + export. Touches no Tauri, tray or single-instance
//! lock; reads the settings database read-only.
#![allow(clippy::print_stderr, reason = "headless CLI reports progress and errors on stderr")]

use crate::core::{data_dir, now_iso};
use anyhow::Context;
use std::io::Write;
use std::path::{Path, PathBuf};
use tokio::sync::mpsc;
use vf_core::{
    DeviceKind, ExportFormat, JobState, MeetingSegment, ModelId, ModelSpec, ModelStatus, Paths, Recording, RecordingId,
    RecordingState, Settings, Speaker, SpeechEngine, SttOptions, SttResult, TimedText,
};

/// Exit code when the model is not on disk.
pub const EXIT_MODEL_MISSING: i32 = 3;

enum Failure {
    ModelMissing(String),
    Other(anyhow::Error),
}

impl From<anyhow::Error> for Failure {
    fn from(e: anyhow::Error) -> Failure {
        Failure::Other(e)
    }
}

/// Returns the process exit code. The transcript goes to stdout or `out`; progress and errors go to stderr.
pub fn run(file: PathBuf, format: ExportFormat, model: Option<ModelId>, out: Option<PathBuf>) -> i32 {
    let rt = match tokio::runtime::Builder::new_multi_thread().enable_all().build() {
        Ok(rt) => rt,
        Err(e) => {
            eprintln!("voiceflow transcribe: starting the runtime: {e}");
            return 1;
        }
    };
    match rt.block_on(transcribe(&file, format, model, out.as_deref())) {
        Ok(()) => 0,
        Err(Failure::ModelMissing(msg)) => {
            eprintln!("voiceflow transcribe: {msg}");
            EXIT_MODEL_MISSING
        }
        Err(Failure::Other(e)) => {
            eprintln!("voiceflow transcribe: {e:#}");
            1
        }
    }
}

async fn transcribe(
    file: &Path,
    format: ExportFormat,
    model: Option<ModelId>,
    out: Option<&Path>,
) -> Result<(), Failure> {
    if !file.is_file() {
        return Err(anyhow::anyhow!("{} is not a file", file.display()).into());
    }
    let paths = Paths::under(data_dir());
    let settings = match vf_store::read_settings(&paths.db) {
        Ok(s) => s.unwrap_or_default(),
        Err(e) => {
            eprintln!("voiceflow transcribe: using default settings ({e:#})");
            Settings::default()
        }
    };
    let model_id = model.unwrap_or_else(|| settings.stt.model.clone());
    let spec = find_model(&paths.models, &model_id)
        .with_context(|| format!("unknown model {} (see `voiceflow` Settings, Speech model)", model_id.0))?;
    let downloader = vf_stt::Downloader::new(paths.models.clone());
    if !matches!(downloader.status(&spec), ModelStatus::Ready) {
        return Err(Failure::ModelMissing(format!(
            "model {} is not downloaded to {}; download it in VoiceFlow or pass --model <id>",
            model_id.0,
            paths.models.display()
        )));
    }

    let wav = std::env::temp_dir().join(format!("voiceflow-transcribe-{}.wav", std::process::id()));
    let _cleanup = RemoveOnDrop(wav.clone());
    eprintln!("decoding {}", file.display());
    let (src, dest) = (file.to_path_buf(), wav.clone());
    let info = tokio::task::spawn_blocking(move || vf_audio::decode::decode_to_wav(&src, &dest))
        .await
        .context("decode task")??;

    eprintln!("loading {}", model_id.0);
    let exe = std::env::current_exe().context("locating the voiceflow executable")?;
    let engine = vf_stt::Supervisor::new(exe);
    engine.load(&spec, &downloader.path(&spec), settings.stt.compute).await?;

    let opts = SttOptions { language: settings.stt.language.clone(), word_timestamps: true, ..Default::default() };
    let channels = vf_meetings::channels_for(info.channels as u8);
    let mut results = Vec::new();
    for ch in channels {
        let (tx, mut rx) = mpsc::channel::<f32>(64);
        let label = format!("{ch:?}");
        let relay = tokio::spawn(async move {
            while let Some(p) = rx.recv().await {
                eprint!("\rtranscribing {label}: {:3.0}%", p.clamp(0.0, 1.0) * 100.0);
            }
            eprintln!();
        });
        let result = engine.transcribe_file(&wav, ch, opts.clone(), tx).await;
        let _ = relay.await;
        results.push(timed(result.with_context(|| format!("transcribing the {ch:?} channel"))?));
    }
    let segments: Vec<MeetingSegment> = match &results[..] {
        [left, right] => vf_meetings::merge_channels(left, right),
        [mono] => mono
            .iter()
            .filter(|t| !t.text.trim().is_empty())
            .map(|t| MeetingSegment {
                start_ms: t.start_ms,
                end_ms: t.end_ms.max(t.start_ms),
                speaker: Speaker::Unknown,
                text: t.text.trim().to_string(),
            })
            .collect(),
        _ => Vec::new(),
    };

    let now = now_iso();
    let recording = Recording {
        id: RecordingId(0),
        title: file.file_stem().map(|s| s.to_string_lossy().into_owned()),
        audio_path: file.to_path_buf(),
        duration_ms: info.duration_ms,
        channels: info.channels as u8,
        sources: if info.channels == 2 { vec![DeviceKind::Mic, DeviceKind::Loopback] } else { vec![DeviceKind::Mic] },
        state: RecordingState::Finished,
        transcript: JobState::Done,
        summary: JobState::Idle,
        summary_text: None,
        notes: None,
        created_at: now.clone(),
        updated_at: now,
        imported_from_v1: false,
    };
    let text = vf_meetings::export(&recording, &segments, format);
    match out {
        Some(path) => std::fs::write(path, &text).with_context(|| format!("writing {}", path.display()))?,
        None => {
            let mut stdout = std::io::stdout().lock();
            stdout.write_all(text.as_bytes()).and_then(|_| stdout.flush()).context("writing to stdout")?;
        }
    }
    Ok(())
}

fn find_model(models_dir: &Path, id: &ModelId) -> Option<ModelSpec> {
    vf_stt::catalog::find(id).or_else(|| vf_stt::imported_models(models_dir).into_iter().find(|m| &m.id == id))
}

/// Same fallback as the meeting job queue: an engine without segment timings still yields one segment.
fn timed(r: SttResult) -> Vec<TimedText> {
    if r.segments.is_empty() && !r.text.trim().is_empty() {
        return vec![TimedText { start_ms: 0, end_ms: r.timings.audio_ms, text: r.text }];
    }
    r.segments
}

struct RemoveOnDrop(PathBuf);

impl Drop for RemoveOnDrop {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}
