//! A server of its own on this computer, and a key made for each run.
#![allow(dead_code, reason = "each test program uses a part of it")]

use base64::{Engine, engine::general_purpose::STANDARD};
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;
use vf_core::UpdateState;
use vf_update::{Config, Host, Install, Updater};

pub const PLATFORM: &str = concat!("linux-", "x86_64", "-appimage");

pub struct Signer(minisign::KeyPair);

impl Signer {
    pub fn new() -> Signer {
        Signer(minisign::KeyPair::generate_unencrypted_keypair().unwrap())
    }
    /// As `tauri signer generate` writes the public half.
    pub fn public(&self) -> String {
        STANDARD.encode(self.0.pk.to_box().unwrap().to_string())
    }
    pub fn sign(&self, text: &str) -> String {
        let signed = minisign::sign(None, &self.0.sk, text.as_bytes(), Some("timestamp:1\tfile:release.json"), None);
        STANDARD.encode(signed.unwrap().to_string())
    }
}

pub fn sha256(bytes: &[u8]) -> String {
    Sha256::digest(bytes).iter().map(|b| format!("{b:02x}")).collect()
}

#[derive(Clone, Default)]
pub struct Reply {
    pub body: Vec<u8>,
    /// Closes the connection after this many bytes of the body.
    pub cut: Option<usize>,
    /// Between pieces of 16 KiB.
    pub pause: Duration,
}

#[derive(Default)]
pub struct Served {
    pub replies: Mutex<HashMap<String, Reply>>,
    /// The head of every request.
    pub asked: Mutex<Vec<String>>,
}

pub struct Server {
    pub url: String,
    pub served: Arc<Served>,
}

impl Server {
    pub async fn start() -> Server {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        let served = Arc::new(Served::default());
        let all = served.clone();
        tokio::spawn(async move {
            while let Ok((sock, _)) = listener.accept().await {
                tokio::spawn(answer(sock, all.clone()));
            }
        });
        Server { url, served }
    }

    pub fn serve(&self, path: &str, reply: Reply) {
        self.served.replies.lock().unwrap().insert(path.into(), reply);
    }

    pub fn body(&self, path: &str, body: impl Into<Vec<u8>>) {
        self.serve(path, Reply { body: body.into(), ..Default::default() });
    }

    /// Puts a release and its file on the server.
    pub fn offer(&self, signer: &Signer, version: &str, percent: u8, file: &[u8]) {
        self.body("/file", file);
        self.body("/stable.json", self.manifest(signer, version, percent, file));
    }

    pub fn manifest(&self, signer: &Signer, version: &str, percent: u8, file: &[u8]) -> String {
        let release = serde_json::json!({ "version": version, "files": {
            PLATFORM: { "url": format!("{}/file", self.url), "sha256": sha256(file), "size": file.len() }
        }})
        .to_string();
        let signature = signer.sign(&release);
        serde_json::json!({ "release": release, "signature": signature, "rollout": { "percent": percent } }).to_string()
    }

    /// Requests for `path` so far.
    pub fn count(&self, path: &str) -> usize {
        let line = format!("GET {path} ");
        self.served.asked.lock().unwrap().iter().filter(|r| r.starts_with(&line)).count()
    }
}

async fn answer(mut sock: tokio::net::TcpStream, served: Arc<Served>) {
    let mut head = Vec::new();
    let mut buf = [0u8; 4096];
    while !head.ends_with(b"\r\n\r\n") {
        match sock.read(&mut buf).await {
            Ok(n) if n > 0 => head.extend_from_slice(&buf[..n]),
            _ => return,
        }
    }
    let head = String::from_utf8_lossy(&head).to_string();
    let path = head.split(' ').nth(1).unwrap_or_default().to_string();
    let from: usize = head
        .lines()
        .find_map(|l| l.to_ascii_lowercase().strip_prefix("range: bytes=").map(str::to_string))
        .and_then(|r| r.trim_end_matches('-').parse().ok())
        .unwrap_or(0);
    served.asked.lock().unwrap().push(head);
    let reply = served.replies.lock().unwrap().get(&path).cloned();
    let Some(reply) = reply else {
        sock.write_all(b"HTTP/1.1 404 Not Found\r\ncontent-length: 0\r\nconnection: close\r\n\r\n").await.ok();
        return;
    };
    let rest = &reply.body[from.min(reply.body.len())..];
    let status = if from > 0 { "206 Partial Content" } else { "200 OK" };
    let head = format!("HTTP/1.1 {status}\r\ncontent-length: {}\r\nconnection: close\r\n\r\n", rest.len());
    if sock.write_all(head.as_bytes()).await.is_err() {
        return;
    }
    for piece in rest[..reply.cut.unwrap_or(rest.len()).min(rest.len())].chunks(16 << 10) {
        if sock.write_all(piece).await.is_err() {
            return;
        }
        if !reply.pause.is_zero() {
            tokio::time::sleep(reply.pause).await;
        }
    }
    sock.shutdown().await.ok();
}

/// The app around the updater: whether somebody talks, and what the pages were told.
#[derive(Default)]
pub struct App {
    pub busy: AtomicBool,
    pub told: Mutex<Vec<UpdateState>>,
}

impl Host for App {
    fn busy(&self) -> bool {
        self.busy.load(Ordering::SeqCst)
    }
    fn changed(&self, state: &UpdateState) {
        self.told.lock().unwrap().push(state.clone());
    }
}

/// One installed copy, version 2.0.0, in a folder of its own.
pub struct Copy {
    pub tmp: tempfile::TempDir,
    pub app: Arc<App>,
    pub up: Arc<Updater>,
}

pub const OLD_APP: &[u8] = b"#!/bin/sh\necho the old one\n";

impl Copy {
    pub fn new(server: &Server, signer: &Signer, bucket: u8) -> Copy {
        let tmp = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(tmp.path().join("updates")).unwrap();
        std::fs::write(tmp.path().join("updates/state.json"), format!("{{\"bucket\":{bucket}}}")).unwrap();
        let program = tmp.path().join("VoiceFlow.AppImage");
        std::fs::write(&program, OLD_APP).unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&program, std::fs::Permissions::from_mode(0o750)).unwrap();
        }
        let app = Arc::new(App::default());
        let up = Copy::open(tmp.path(), &server.url, signer, app.clone(), "2.0.0", None);
        Copy { tmp, app, up }
    }

    pub fn open(
        dir: &Path,
        server: &str,
        signer: &Signer,
        app: Arc<App>,
        version: &str,
        install: Option<Install>,
    ) -> Arc<Updater> {
        Arc::new(Updater::new(
            Config {
                url: format!("{server}/stable.json"),
                key: vf_update::Key::parse(&signer.public()).unwrap(),
                current: version.parse().unwrap(),
                dir: dir.join("updates"),
                install: install.unwrap_or(Install::AppImage(dir.join("VoiceFlow.AppImage"))),
                platform: "linux-x86_64".into(),
            },
            app,
        ))
    }

    pub fn program(&self) -> PathBuf {
        self.tmp.path().join("VoiceFlow.AppImage")
    }

    pub fn state(&self) -> UpdateState {
        self.up.state()
    }

    /// Nothing changed: the same program, and nothing waits to replace it.
    pub fn is_untouched(&self) {
        assert_eq!(std::fs::read(self.program()).unwrap(), OLD_APP);
        assert!(!matches!(self.state(), UpdateState::Ready { .. }), "{:?}", self.state());
        assert!(self.up.install(true).is_err());
        assert_eq!(std::fs::read(self.program()).unwrap(), OLD_APP);
        let beside: Vec<_> = std::fs::read_dir(self.tmp.path()).unwrap().map(|e| e.unwrap().file_name()).collect();
        assert_eq!(beside.len(), 2, "{beside:?}");
    }
}

pub fn ready(version: &str) -> UpdateState {
    UpdateState::Ready { version: version.into() }
}

/// Waits at most 10 s.
pub async fn until(what: &str, done: impl Fn() -> bool) {
    for _ in 0..1000 {
        if done() {
            return;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    panic!("never: {what}");
}
