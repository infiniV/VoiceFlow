//! `voiceflow transcribe <file>`: headless decode + transcribe + export. Touches no Tauri, tray or single-instance
//! lock; reads the settings database read-only.
#![allow(clippy::print_stderr, reason = "headless CLI reports progress and errors on stderr")]

use crate::core::now_iso;
use anyhow::Context;
use std::io::Write;
use std::path::{Path, PathBuf};
use tokio::sync::mpsc;
use vf_core::{
    DeviceKind, ExportFormat, FileJob, JobState, MeetingSegment, ModelId, ModelSpec, ModelStatus, Piece, Recording,
    RecordingId, RecordingState, Settings, Speaker, SpeechEngine, SttOptions,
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
    let typed_in = typed_in(|name| std::env::var_os(name).map(PathBuf::from), std::env::current_exe().ok());
    let (file, out) = (typed_in.join(file), out.map(|o| typed_in.join(o)));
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

/// The folder that the names on the command line start from. An AppImage moves into itself before we run, and leaves the
/// folder it was started in as `OWD`. A program that it starts inherits both names, so they count only from inside it.
fn typed_in(var: impl Fn(&str) -> Option<PathBuf>, exe: Option<PathBuf>) -> PathBuf {
    let inside = var("APPDIR").zip(exe).is_some_and(|(dir, exe)| dir.canonicalize().is_ok_and(|d| exe.starts_with(d)));
    var("OWD").filter(|_| inside).unwrap_or_default()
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
    let paths = vf_core::Profile::current().paths();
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
    let engine = vf_stt::Supervisor::new(exe, tokio::runtime::Handle::current());
    let model_path = downloader.path(&spec);
    engine.load(&spec, &model_path, settings.stt.compute).await?;

    let opts = SttOptions { language: settings.stt.language.clone(), word_timestamps: true, ..Default::default() };
    let channels = vf_meetings::channels_for(info.channels as u8);
    let mut results = Vec::new();
    for ch in channels {
        let (tx, mut rx) = mpsc::unbounded_channel::<Piece>();
        let job = FileJob {
            model: spec.clone(),
            model_path: model_path.clone(),
            compute: settings.stt.compute,
            wav: wav.clone(),
            ch,
            opts: opts.clone(),
            from: 0,
        };
        let label = format!("{ch:?}");
        let relay = tokio::spawn(async move {
            while let Some(p) = rx.recv().await {
                eprint!("\rtranscribing {label}: {:3.0}%", p.progress.clamp(0.0, 1.0) * 100.0);
            }
            eprintln!();
        });
        let result = engine.transcribe_file(job, tx).await;
        let _ = relay.await;
        results.push(result.with_context(|| format!("transcribing the {ch:?} channel"))?.segments);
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

struct RemoveOnDrop(PathBuf);

impl Drop for RemoveOnDrop {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_start_from_the_folder_the_user_is_in() {
        let mount = std::env::temp_dir().canonicalize().unwrap();
        let owd = PathBuf::from("/home/me/notes");
        let var = |name: &str| match name {
            "APPDIR" => Some(mount.clone()),
            "OWD" => Some(owd.clone()),
            _ => None,
        };
        assert_eq!(typed_in(var, Some(mount.join("usr/bin/voiceflow"))), owd);
        // Started by a program from another AppImage, and started without one.
        assert_eq!(typed_in(var, Some("/usr/bin/voiceflow".into())), PathBuf::new());
        assert_eq!(typed_in(|_| None, Some("/usr/bin/voiceflow".into())), PathBuf::new());
    }
}
