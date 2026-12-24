#![allow(clippy::print_stdout, reason = "harness = false test binary prints its own results")]
use std::path::Path;
use std::time::Duration;
use vf_core::{
    Channel, ComputePref, EngineInfo, ModelFamily, ModelId, ModelRole, ModelSpec, SessionId, SpeechEngine, SttOptions,
};
use vf_stt::Supervisor;
use vf_stt::worker::{Decoded, Engine, Fault};

const GPU_FAULT_SAMPLE: f32 = 9.0;

struct Fake {
    gpu: bool,
}

impl Engine for Fake {
    fn load(&mut self, spec: &ModelSpec, _: &Path, compute: ComputePref) -> Result<EngineInfo, Fault> {
        self.gpu = compute != ComputePref::Cpu;
        let backend = if self.gpu { "vulkan:fake" } else { "cpu" };
        Ok(EngineInfo { model: spec.id.clone(), backend: backend.into(), load_ms: 1 })
    }
    fn decode(&mut self, pcm: &[f32], _: &SttOptions, _: bool) -> Result<Decoded, Fault> {
        if self.gpu && pcm.contains(&GPU_FAULT_SAMPLE) {
            return Err(Fault { message: "device lost".into(), gpu: true });
        }
        Ok(Decoded { text: format!("{} samples", pcm.len()), ..Default::default() })
    }
    fn vad_frame(&self) -> Option<usize> {
        None
    }
    fn vad_feed(&mut self, _: &[f32]) -> Vec<f32> {
        Vec::new()
    }
    fn vad_reset(&mut self) {}
    fn vad_spans(&mut self, _: &[f32]) -> Option<Vec<(usize, usize)>> {
        None
    }
}

fn spec() -> ModelSpec {
    ModelSpec {
        id: ModelId("custom:fake".into()),
        name: "fake".into(),
        family: ModelFamily::Whisper,
        file: "fake.gguf".into(),
        url: String::new(),
        mirror: None,
        bytes: 0,
        sha256: String::new(),
        languages: vec![],
        vocabulary: false,
        word_timestamps: false,
        role: ModelRole::Default,
        gpu_recommended: false,
    }
}

fn supervisor() -> Supervisor {
    Supervisor::new(std::env::current_exe().unwrap())
}

fn kill_hard(pid: u32) -> bool {
    let pid = pid.to_string();
    let mut cmd = if cfg!(windows) {
        let mut c = std::process::Command::new("taskkill");
        c.args(["/F", "/PID", &pid]);
        c
    } else {
        let mut c = std::process::Command::new("kill");
        c.args(["-9", &pid]);
        c
    };
    cmd.status().is_ok_and(|s| s.success())
}

async fn dictate(sup: &Supervisor, s: u64, pcm: Vec<f32>) -> anyhow::Result<String> {
    let s = SessionId(s);
    sup.begin(s, SttOptions::default()).await?;
    for c in pcm.chunks(1600) {
        sup.push(s, c.to_vec()).await?;
    }
    Ok(sup.finish(s).await?.text)
}

async fn restarts_after_the_worker_is_killed() {
    let sup = supervisor();
    sup.load(&spec(), Path::new("/fake.gguf"), ComputePref::Cpu).await.unwrap();
    assert_eq!(dictate(&sup, 1, vec![0.0; 16_000]).await.unwrap(), "16000 samples");

    let s = SessionId(2);
    sup.begin(s, SttOptions::default()).await.unwrap();
    sup.push(s, vec![0.0; 8_000]).await.unwrap();
    let pid = sup.worker_pid().await.unwrap();
    assert!(kill_hard(pid), "kill worker {pid}");
    tokio::time::sleep(Duration::from_millis(100)).await;
    sup.push(s, vec![0.0; 8_000]).await.unwrap();
    let r = sup.finish(s).await.unwrap();
    assert_eq!(r.text, "16000 samples", "the held session is replayed onto the new worker");
    assert_eq!(sup.restarts().await, 1);
    assert_ne!(sup.worker_pid().await.unwrap(), pid);
    assert_eq!(dictate(&sup, 3, vec![0.0; 3_200]).await.unwrap(), "3200 samples");
}

async fn gpu_fault_restarts_cpu_only() {
    let sup = supervisor();
    let info = sup.load(&spec(), Path::new("/fake.gguf"), ComputePref::Gpu).await.unwrap();
    assert_eq!(info.backend, "vulkan:fake");
    let mut pcm = vec![0.0; 16_000];
    pcm[100] = GPU_FAULT_SAMPLE;
    assert_eq!(dictate(&sup, 1, pcm).await.unwrap(), "16000 samples");
    assert_eq!(sup.info().unwrap().backend, "cpu");
    assert_eq!(sup.restarts().await, 1);
}

async fn transcribe_file_reports_progress() {
    let dir = std::env::temp_dir().join(format!("vf-stt-sup-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let wav = dir.join("a.wav");
    let ws = hound::WavSpec {
        channels: 2,
        sample_rate: 16_000,
        bits_per_sample: 16,
        sample_format: hound::SampleFormat::Int,
    };
    let mut w = hound::WavWriter::create(&wav, ws).unwrap();
    for _ in 0..16_000 * 3 {
        w.write_sample(1000i16).unwrap();
        w.write_sample(0i16).unwrap();
    }
    w.finalize().unwrap();

    let sup = supervisor();
    assert!(
        sup.transcribe_file(&wav, Channel::Left, SttOptions::default(), tokio::sync::mpsc::channel(8).0).await.is_err()
    );
    sup.load(&spec(), Path::new("/fake.gguf"), ComputePref::Cpu).await.unwrap();
    let (tx, mut rx) = tokio::sync::mpsc::channel(64);
    let r = sup.transcribe_file(&wav, Channel::Left, SttOptions::default(), tx).await.unwrap();
    assert_eq!(r.text, "48000 samples");
    assert_eq!(r.timings.audio_ms, 3000);
    let mut seen = Vec::new();
    while let Ok(p) = rx.try_recv() {
        seen.push(p);
    }
    assert_eq!(seen.first(), Some(&0.0));
    assert_eq!(seen.last(), Some(&1.0));
    std::fs::remove_dir_all(&dir).unwrap();
}

fn alive(pid: u32) -> bool {
    // A reaped child has no /proc entry; a zombie would show state Z.
    match std::fs::read_to_string(format!("/proc/{pid}/status")) {
        Ok(status) => !status.lines().any(|l| l.starts_with("State:") && l.contains('Z')),
        Err(_) => false,
    }
}

async fn unload_stops_worker_and_reload_works() {
    let sup = supervisor();
    sup.load(&spec(), Path::new("/fake.gguf"), ComputePref::Cpu).await.unwrap();
    let pid = sup.worker_pid().await.unwrap();
    assert!(sup.info().is_some());

    sup.unload().await;
    assert!(sup.info().is_none(), "info is cleared");
    assert_eq!(sup.worker_pid().await, None);
    if cfg!(target_os = "linux") {
        assert!(!alive(pid), "worker {pid} is gone");
    }
    sup.unload().await;

    // A session after an unload respawns the worker with the kept model.
    assert_eq!(dictate(&sup, 1, vec![0.0; 3_200]).await.unwrap(), "3200 samples");
    assert_ne!(sup.worker_pid().await.unwrap(), pid);
    assert_eq!(sup.restarts().await, 0, "a reload after unload is not a crash restart");

    sup.unload().await;
    let info = sup.load(&spec(), Path::new("/fake.gguf"), ComputePref::Cpu).await.unwrap();
    assert_eq!(info.backend, "cpu");
    assert_eq!(sup.info(), Some(info));
    assert_eq!(dictate(&sup, 2, vec![0.0; 1_600]).await.unwrap(), "1600 samples");
    assert_eq!(sup.restarts().await, 0);
}

type Test = std::pin::Pin<Box<dyn std::future::Future<Output = ()>>>;

fn main() {
    if std::env::args().nth(1).as_deref() == Some("stt-worker") {
        let mut engine = Fake { gpu: false };
        std::process::exit(vf_stt::worker::serve(&mut engine, std::io::stdin(), std::io::stdout().lock()));
    }
    let filter = std::env::args().skip(1).find(|a| !a.starts_with('-'));
    let rt = tokio::runtime::Builder::new_multi_thread().enable_all().build().unwrap();
    let tests: [(&str, Test); 4] = [
        ("restarts_after_the_worker_is_killed", Box::pin(restarts_after_the_worker_is_killed())),
        ("gpu_fault_restarts_cpu_only", Box::pin(gpu_fault_restarts_cpu_only())),
        ("transcribe_file_reports_progress", Box::pin(transcribe_file_reports_progress())),
        ("unload_stops_worker_and_reload_works", Box::pin(unload_stops_worker_and_reload_works())),
    ];
    let mut ran = 0;
    for (name, test) in tests {
        if filter.as_deref().is_some_and(|f| !name.contains(f)) {
            continue;
        }
        rt.block_on(test);
        println!("test {name} ... ok");
        ran += 1;
    }
    println!("test result: ok. {ran} passed");
}
