use anyhow::{Context, anyhow, bail};
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tokio::io::AsyncWriteExt;
use tokio::sync::mpsc;
use vf_core::{ModelFamily, ModelId, ModelRole, ModelSpec, ModelStatus, Result, remove_inside};

const PROGRESS_EVERY: Duration = Duration::from_millis(100);
const IMPORT_SUFFIX: &str = ".vfmodel.json";

/// Resumable, checksummed model downloads into `models_dir`.
pub struct Downloader {
    dir: PathBuf,
    http: reqwest::Client,
    active: Mutex<HashMap<ModelId, (Arc<AtomicBool>, ModelStatus)>>,
}

enum Attempt {
    Done,
    Cancelled,
    Failed(anyhow::Error),
}

impl Downloader {
    pub fn new(models_dir: PathBuf) -> Downloader {
        let http = reqwest::Client::builder()
            .user_agent(concat!("voiceflow/", env!("CARGO_PKG_VERSION")))
            .connect_timeout(Duration::from_secs(20))
            .read_timeout(Duration::from_secs(60))
            .build()
            .expect("http client");
        Downloader { dir: models_dir, http, active: Mutex::new(HashMap::new()) }
    }

    pub fn path(&self, spec: &ModelSpec) -> PathBuf {
        self.dir.join(&spec.file)
    }

    fn part(&self, spec: &ModelSpec) -> PathBuf {
        self.dir.join(format!("{}.part", spec.file))
    }

    pub fn status(&self, spec: &ModelSpec) -> ModelStatus {
        if let Some((_, st)) = self.active.lock().unwrap_or_else(|e| e.into_inner()).get(&spec.id) {
            return st.clone();
        }
        match std::fs::metadata(self.path(spec)) {
            Ok(m) if spec.bytes == 0 || m.len() == spec.bytes => ModelStatus::Ready,
            _ => ModelStatus::Missing,
        }
    }

    fn set_status(&self, id: &ModelId, st: ModelStatus) {
        if let Some(e) = self.active.lock().unwrap_or_else(|e| e.into_inner()).get_mut(id) {
            e.1 = st;
        }
    }

    /// Resumes a partial file, verifies sha256, renames atomically. Progress at no more than 10 Hz.
    pub async fn download(&self, spec: &ModelSpec, progress: mpsc::Sender<ModelStatus>) -> Result<PathBuf> {
        let dest = self.path(spec);
        if matches!(self.status(spec), ModelStatus::Ready) {
            return Ok(dest);
        }
        let cancel = Arc::new(AtomicBool::new(false));
        {
            let mut active = self.active.lock().unwrap_or_else(|e| e.into_inner());
            if active.contains_key(&spec.id) {
                bail!("{} is already downloading", spec.id);
            }
            let st = ModelStatus::Downloading { done: 0, total: spec.bytes, bps: 0 };
            active.insert(spec.id.clone(), (cancel.clone(), st));
        }
        let r = self.run(spec, &cancel, &progress).await;
        self.active.lock().unwrap_or_else(|e| e.into_inner()).remove(&spec.id);
        let final_status = match &r {
            Ok(_) => ModelStatus::Ready,
            Err(e) => ModelStatus::Failed { error: format!("{e:#}") },
        };
        let _ = progress.send(final_status).await;
        r
    }

    async fn run(
        &self,
        spec: &ModelSpec,
        cancel: &AtomicBool,
        progress: &mpsc::Sender<ModelStatus>,
    ) -> Result<PathBuf> {
        tokio::fs::create_dir_all(&self.dir).await.with_context(|| format!("create {}", self.dir.display()))?;
        let part = self.part(spec);
        let urls = std::iter::once(spec.url.as_str()).chain(spec.mirror.as_deref());
        let mut errors = Vec::new();
        let mut done = false;
        for url in urls {
            match self.fetch(spec, url, &part, cancel, progress).await {
                Attempt::Done => {
                    done = true;
                    break;
                }
                Attempt::Cancelled => bail!("download of {} cancelled", spec.id),
                Attempt::Failed(e) => {
                    log::warn!("download {} from {url} failed: {e:#}", spec.id);
                    errors.push(format!("{url}: {e:#}"));
                }
            }
        }
        if !done {
            bail!("download of {} failed: {}", spec.id, errors.join("; "));
        }
        let hash = sha256_file(&part).await?;
        if !hash.eq_ignore_ascii_case(&spec.sha256) {
            let _ = remove_inside(&self.dir, &part);
            bail!("checksum mismatch for {}: got {hash}, want {}", spec.id, spec.sha256);
        }
        let dest = self.path(spec);
        tokio::fs::rename(&part, &dest).await.with_context(|| format!("rename to {}", dest.display()))?;
        Ok(dest)
    }

    async fn fetch(
        &self,
        spec: &ModelSpec,
        url: &str,
        part: &Path,
        cancel: &AtomicBool,
        progress: &mpsc::Sender<ModelStatus>,
    ) -> Attempt {
        let have = tokio::fs::metadata(part).await.map(|m| m.len()).unwrap_or(0);
        if spec.bytes > 0 && have == spec.bytes {
            return Attempt::Done;
        }
        if spec.bytes > 0 && have > spec.bytes {
            let _ = remove_inside(&self.dir, part);
            return Box::pin(self.fetch(spec, url, part, cancel, progress)).await;
        }
        let mut req = self.http.get(url);
        if have > 0 {
            req = req.header(reqwest::header::RANGE, format!("bytes={have}-"));
        }
        let mut resp = match req.send().await {
            Ok(r) => r,
            Err(e) => return Attempt::Failed(e.into()),
        };
        let status = resp.status();
        let (mut done, append) = match status.as_u16() {
            206 => (have, true),
            200 => (0, false),
            416 if have > 0 => {
                let _ = remove_inside(&self.dir, part);
                return Attempt::Failed(anyhow!("server refused range {have}-; partial discarded"));
            }
            _ => return Attempt::Failed(anyhow!("HTTP {status}")),
        };
        let total = if spec.bytes > 0 { spec.bytes } else { done + resp.content_length().unwrap_or(0) };
        let file =
            tokio::fs::OpenOptions::new().create(true).write(true).append(append).truncate(!append).open(part).await;
        let mut file = match file {
            Ok(f) => f,
            Err(e) => return Attempt::Failed(e.into()),
        };
        let started = Instant::now();
        let started_at = done;
        let mut last = Instant::now() - PROGRESS_EVERY;
        loop {
            if cancel.load(Ordering::Relaxed) {
                let _ = file.flush().await;
                return Attempt::Cancelled;
            }
            let chunk = match resp.chunk().await {
                Ok(Some(c)) => c,
                Ok(None) => break,
                Err(e) => {
                    let _ = file.flush().await;
                    return Attempt::Failed(e.into());
                }
            };
            if let Err(e) = file.write_all(&chunk).await {
                return Attempt::Failed(e.into());
            }
            done += chunk.len() as u64;
            if last.elapsed() >= PROGRESS_EVERY {
                last = Instant::now();
                let secs = started.elapsed().as_secs_f64().max(0.001);
                let bps = ((done - started_at) as f64 / secs) as u64;
                let st = ModelStatus::Downloading { done, total, bps };
                self.set_status(&spec.id, st.clone());
                let _ = progress.try_send(st);
            }
        }
        if let Err(e) = async {
            file.flush().await?;
            file.sync_all().await
        }
        .await
        {
            return Attempt::Failed(e.into());
        }
        if spec.bytes > 0 && done != spec.bytes {
            return Attempt::Failed(anyhow!("got {done} of {} bytes", spec.bytes));
        }
        Attempt::Done
    }

    pub fn cancel(&self, id: &ModelId) {
        if let Some((flag, _)) = self.active.lock().unwrap_or_else(|e| e.into_inner()).get(id) {
            flag.store(true, Ordering::Relaxed);
        }
    }

    pub fn delete(&self, spec: &ModelSpec) -> Result<()> {
        for p in [self.path(spec), self.part(spec), self.dir.join(format!("{}{IMPORT_SUFFIX}", spec.file))] {
            let gone = remove_inside(&self.dir, &p).with_context(|| format!("delete {}", p.display()))?;
            if !gone && p.exists() {
                bail!("{} is a link to a file outside VoiceFlow's folder, so it stays", p.display());
            }
        }
        Ok(())
    }
}

async fn sha256_file(path: &Path) -> Result<String> {
    let path = path.to_path_buf();
    tokio::task::spawn_blocking(move || {
        let mut f = std::fs::File::open(&path).with_context(|| format!("open {}", path.display()))?;
        let mut h = Sha256::new();
        let mut buf = vec![0u8; 1 << 20];
        loop {
            let n = f.read(&mut buf)?;
            if n == 0 {
                break;
            }
            h.update(&buf[..n]);
        }
        Ok(hex(&h.finalize()))
    })
    .await?
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn family_of(arch: &str) -> ModelFamily {
    let a = arch.to_ascii_lowercase();
    if a.contains("parakeet") || a.contains("fastconformer") {
        ModelFamily::Parakeet
    } else if a.contains("cohere") {
        ModelFamily::CohereTranscribe
    } else if a.contains("qwen") {
        ModelFamily::Qwen3Asr
    } else if a.contains("gigaam") {
        ModelFamily::GigaAm
    } else if a.contains("silero") || a.contains("vad") {
        ModelFamily::Vad
    } else {
        ModelFamily::Whisper
    }
}

/// Copies a user-chosen model file into `models_dir` and returns its spec, with id `custom:<name>`.
pub fn import_model_file(models_dir: &Path, src: &Path) -> Result<ModelSpec> {
    let mut magic = [0u8; 4];
    std::fs::File::open(src)
        .and_then(|mut f| f.read_exact(&mut magic))
        .with_context(|| format!("read {}", src.display()))?;
    if &magic != b"GGUF" && &magic != b"lmgg" {
        bail!("{} is not a GGUF or whisper.cpp model", src.display());
    }
    let meta = transcribe_cpp::Model::load_with(
        src,
        &transcribe_cpp::ModelOptions { metadata_only: true, ..Default::default() },
    )
    .map_err(|e| anyhow!("{} is not a model transcribe.cpp can load: {e}", src.display()))?;
    let arch = meta.arch();
    let stem = src.file_stem().and_then(|s| s.to_str()).context("model file name")?;
    let name: String = stem
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() || c == '-' || c == '_' || c == '.' { c } else { '-' })
        .collect();
    let ext = src.extension().and_then(|e| e.to_str()).unwrap_or("gguf");
    let file = format!("custom-{name}.{ext}");
    std::fs::create_dir_all(models_dir)?;
    let dest = models_dir.join(&file);
    let tmp = models_dir.join(format!("{file}.part"));
    let mut input = std::fs::File::open(src)?;
    let mut out = std::fs::File::create(&tmp)?;
    let mut h = Sha256::new();
    let mut buf = vec![0u8; 1 << 20];
    let mut bytes = 0u64;
    loop {
        let n = input.read(&mut buf)?;
        if n == 0 {
            break;
        }
        h.update(&buf[..n]);
        std::io::Write::write_all(&mut out, &buf[..n])?;
        bytes += n as u64;
    }
    out.sync_all()?;
    drop(out);
    std::fs::rename(&tmp, &dest)?;
    let spec = ModelSpec {
        id: ModelId(format!("{}{name}", vf_core::CUSTOM_MODEL_PREFIX)),
        name: stem.to_string(),
        family: family_of(&arch),
        file: file.clone(),
        url: String::new(),
        mirror: None,
        bytes,
        sha256: hex(&h.finalize()),
        languages: Vec::new(),
        vocabulary: false,
        word_timestamps: false,
        role: ModelRole::Accurate,
        gpu_recommended: false,
    };
    std::fs::write(models_dir.join(format!("{file}{IMPORT_SUFFIX}")), serde_json::to_vec_pretty(&spec)?)?;
    Ok(spec)
}

/// Specs of every model previously imported into `models_dir`.
pub fn imported_models(models_dir: &Path) -> Vec<ModelSpec> {
    let Ok(dir) = std::fs::read_dir(models_dir) else { return Vec::new() };
    let mut out: Vec<ModelSpec> = dir
        .flatten()
        .filter(|e| e.file_name().to_string_lossy().ends_with(IMPORT_SUFFIX))
        .filter_map(|e| serde_json::from_slice::<ModelSpec>(&std::fs::read(e.path()).ok()?).ok())
        .filter(|s| models_dir.join(&s.file).is_file())
        .collect();
    out.sort_by(|a, b| a.id.cmp(&b.id));
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    async fn server(body: Vec<u8>) -> (String, Arc<Mutex<Vec<String>>>) {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        let ranges = Arc::new(Mutex::new(Vec::new()));
        let seen = ranges.clone();
        tokio::spawn(async move {
            loop {
                let Ok((mut sock, _)) = listener.accept().await else { return };
                let body = body.clone();
                let seen = seen.clone();
                tokio::spawn(async move {
                    let mut req = Vec::new();
                    let mut buf = [0u8; 1024];
                    while !req.windows(4).any(|w| w == b"\r\n\r\n") {
                        let n = sock.read(&mut buf).await.unwrap();
                        if n == 0 {
                            return;
                        }
                        req.extend_from_slice(&buf[..n]);
                    }
                    let req = String::from_utf8_lossy(&req).to_string();
                    let path = req.split_whitespace().nth(1).unwrap_or("").to_string();
                    let range = req.lines().find_map(|l| {
                        l.to_ascii_lowercase().strip_prefix("range: bytes=").map(|r| r.trim().to_string())
                    });
                    let head = if path != "/ok" {
                        "HTTP/1.1 500 Internal Server Error\r\ncontent-length: 0\r\nconnection: close\r\n\r\n"
                            .to_string()
                    } else if let Some(r) = &range {
                        seen.lock().unwrap().push(r.clone());
                        let from: usize = r.trim_end_matches('-').parse().unwrap();
                        let len = body.len() - from;
                        let end = body.len() - 1;
                        let head = format!(
                            "HTTP/1.1 206 Partial Content\r\ncontent-length: {len}\r\ncontent-range: bytes {from}-{end}/{}\r\nconnection: close\r\n\r\n",
                            body.len()
                        );
                        sock.write_all(head.as_bytes()).await.unwrap();
                        sock.write_all(&body[from..]).await.unwrap();
                        return;
                    } else {
                        format!("HTTP/1.1 200 OK\r\ncontent-length: {}\r\nconnection: close\r\n\r\n", body.len())
                    };
                    sock.write_all(head.as_bytes()).await.unwrap();
                    if path == "/ok" {
                        sock.write_all(&body).await.unwrap();
                    }
                });
            }
        });
        (base, ranges)
    }

    fn body() -> Vec<u8> {
        (0..300_000u32).map(|i| (i * 7 % 251) as u8).collect()
    }

    fn spec_for(body: &[u8], url: String, mirror: Option<String>) -> ModelSpec {
        ModelSpec {
            id: ModelId("test-model".into()),
            name: "test".into(),
            family: ModelFamily::Whisper,
            file: "test.gguf".into(),
            url,
            mirror,
            bytes: body.len() as u64,
            sha256: hex(&Sha256::digest(body)),
            languages: vec![],
            vocabulary: false,
            word_timestamps: false,
            role: ModelRole::Default,
            gpu_recommended: false,
        }
    }

    fn tempdir(tag: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("vf-stt-dl-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[tokio::test]
    async fn resumes_a_truncated_partial_with_a_range_request() {
        let body = body();
        let (base, ranges) = server(body.clone()).await;
        let dir = tempdir("resume");
        let dl = Downloader::new(dir.clone());
        let spec = spec_for(&body, format!("{base}/ok"), None);
        std::fs::write(dir.join("test.gguf.part"), &body[..123_456]).unwrap();
        assert_eq!(dl.status(&spec), ModelStatus::Missing);
        let (tx, mut rx) = mpsc::channel(1024);
        let path = dl.download(&spec, tx).await.unwrap();
        assert_eq!(std::fs::read(&path).unwrap(), body);
        assert_eq!(*ranges.lock().unwrap(), vec!["123456-".to_string()]);
        assert!(!dir.join("test.gguf.part").exists());
        assert_eq!(dl.status(&spec), ModelStatus::Ready);
        let mut last = None;
        while let Ok(s) = rx.try_recv() {
            last = Some(s);
        }
        assert_eq!(last, Some(ModelStatus::Ready));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[tokio::test]
    async fn checksum_mismatch_deletes_the_partial() {
        let body = body();
        let (base, _) = server(body.clone()).await;
        let dir = tempdir("sha");
        let dl = Downloader::new(dir.clone());
        let mut spec = spec_for(&body, format!("{base}/ok"), None);
        spec.sha256 = "0".repeat(64);
        let err = dl.download(&spec, mpsc::channel(1024).0).await.unwrap_err();
        assert!(format!("{err}").contains("checksum mismatch"), "{err}");
        assert!(!dir.join("test.gguf.part").exists());
        assert!(!dir.join("test.gguf").exists());
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[tokio::test]
    async fn falls_back_to_the_mirror() {
        let body = body();
        let (base, _) = server(body.clone()).await;
        let dir = tempdir("mirror");
        let dl = Downloader::new(dir.clone());
        let spec = spec_for(&body, format!("{base}/fail"), Some(format!("{base}/ok")));
        let path = dl.download(&spec, mpsc::channel(1024).0).await.unwrap();
        assert_eq!(std::fs::read(&path).unwrap(), body);
        dl.delete(&spec).unwrap();
        assert_eq!(dl.status(&spec), ModelStatus::Missing);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn family_of_detects_new_archs() {
        assert_eq!(family_of("qwen3_asr"), ModelFamily::Qwen3Asr);
        assert_eq!(family_of("gigaam"), ModelFamily::GigaAm);
        assert_eq!(family_of("parakeet"), ModelFamily::Parakeet);
        assert_eq!(family_of("cohere_transcribe"), ModelFamily::CohereTranscribe);
        assert_eq!(family_of("whisper"), ModelFamily::Whisper);
    }

    #[test]
    fn import_rejects_non_models_and_lists_nothing() {
        let dir = tempdir("import");
        let src = dir.join("notes.gguf");
        std::fs::write(&src, b"hello world").unwrap();
        assert!(import_model_file(&dir.join("models"), &src).is_err());
        assert!(imported_models(&dir.join("models")).is_empty());
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    #[ignore = "needs the real model at /data/voiceflow-v2/spikes/models"]
    fn imports_a_real_model() {
        let dir = tempdir("import-real");
        let spec =
            import_model_file(&dir, Path::new("/data/voiceflow-v2/spikes/models/cohere-nano-Q4_K_M.gguf")).unwrap();
        assert_eq!(spec.id.0, "custom:cohere-nano-Q4_K_M");
        assert_eq!(spec.family, ModelFamily::CohereTranscribe);
        assert_eq!(spec.sha256, "96685bb54510d43e6cd7c729d02931a232466721cc4de3cec5d5d4f3438bcf81");
        assert_eq!(imported_models(&dir), vec![spec]);
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
