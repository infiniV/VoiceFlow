//! A model download with the switch on: nothing connects, and one under way stops. The switch is one per process, so
//! this file has one test.

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::sync::mpsc;
use vf_core::{ModelFamily, ModelId, ModelRole, ModelSpec, ModelStatus};
use vf_stt::Downloader;

#[tokio::test(flavor = "multi_thread")]
async fn a_download_obeys_the_offline_switch() {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let connections = Arc::new(AtomicUsize::new(0));
    let seen = connections.clone();
    tokio::spawn(async move {
        loop {
            let (mut sock, _) = listener.accept().await.unwrap();
            seen.fetch_add(1, Ordering::SeqCst);
            tokio::spawn(async move {
                let mut buf = [0u8; 2048];
                let _request = sock.read(&mut buf).await;
                // A thousand bytes of a million, then silence.
                sock.write_all(b"HTTP/1.1 200 OK\r\ncontent-length: 1000000\r\n\r\n").await.ok();
                sock.write_all(&[7u8; 1000]).await.ok();
                tokio::time::sleep(Duration::from_secs(120)).await;
            });
        }
    });
    let dir = std::env::temp_dir().join(format!("vf-stt-offline-{}", std::process::id()));
    let spec = ModelSpec {
        id: ModelId("test-model".into()),
        name: "test".into(),
        family: ModelFamily::Whisper,
        file: "test.gguf".into(),
        url: format!("{base}/a"),
        mirror: Some(format!("{base}/b")),
        bytes: 1_000_000,
        sha256: "00".into(),
        languages: vec![],
        vocabulary: false,
        word_timestamps: false,
        role: ModelRole::Default,
        gpu_recommended: false,
    };
    let d = Arc::new(Downloader::new(dir.clone()));

    vf_net::set_offline(true);
    let (tx, mut rx) = mpsc::channel(8);
    let tried = tokio::time::timeout(Duration::from_secs(20), d.download(&spec, tx)).await.expect("it connected");
    let e = tried.unwrap_err();
    assert!(matches!(e.downcast_ref(), Some(vf_net::Error::Offline)), "{e:#}");
    assert!(matches!(rx.recv().await, Some(ModelStatus::Failed { .. })));
    assert_eq!(connections.load(Ordering::SeqCst), 0);

    vf_net::set_offline(false);
    let (tx, mut rx) = mpsc::channel(64);
    let (running, wanted) = (d.clone(), spec.clone());
    let job = tokio::spawn(async move { running.download(&wanted, tx).await });
    let first = tokio::time::timeout(Duration::from_secs(20), rx.recv()).await.expect("no progress");
    assert!(matches!(first, Some(ModelStatus::Downloading { .. })), "{first:?}");
    vf_net::set_offline(true);
    let e = tokio::time::timeout(Duration::from_secs(20), job).await.expect("it went on").unwrap().unwrap_err();
    assert!(matches!(e.downcast_ref(), Some(vf_net::Error::Offline)), "{e:#}");
    assert_eq!(connections.load(Ordering::SeqCst), 1, "the mirror must not be tried");
    std::fs::remove_dir_all(&dir).ok();
}
