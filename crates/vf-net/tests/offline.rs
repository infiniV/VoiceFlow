//! The switch is one per process, so everything about it is in this one test.

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;
use vf_net::{Client, Error};

/// Counts connections. `/slow` sends one byte of its body and then nothing more.
async fn server() -> (String, Arc<AtomicUsize>) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let count = Arc::new(AtomicUsize::new(0));
    let seen = count.clone();
    tokio::spawn(async move {
        loop {
            let (mut sock, _) = listener.accept().await.unwrap();
            seen.fetch_add(1, Ordering::SeqCst);
            tokio::spawn(async move {
                let mut buf = [0u8; 4096];
                let n = sock.read(&mut buf).await.unwrap_or(0);
                let head = String::from_utf8_lossy(&buf[..n]).to_string();
                sock.write_all(b"HTTP/1.1 200 OK\r\ncontent-length: 2\r\nconnection: close\r\n\r\no").await.ok();
                if head.contains("/slow") {
                    tokio::time::sleep(Duration::from_secs(60)).await;
                }
                sock.write_all(b"k").await.ok();
            });
        }
    });
    (base, count)
}

#[tokio::test(flavor = "multi_thread")]
async fn nothing_leaves_while_the_switch_is_on() {
    let (base, connections) = server().await;
    let client = Client::new(Duration::from_secs(5), None);
    let ask = || client.get(&format!("{base}/x")).query(&[("a", "b c")]).send();

    let reply = ask().await.unwrap();
    assert_eq!((reply.status(), reply.text().await.unwrap().as_str()), (200, "ok"));
    assert_eq!(connections.load(Ordering::SeqCst), 1);

    // The client was made while the network was allowed.
    vf_net::set_offline(true);
    assert!(vf_net::is_offline() && vf_net::allowed().is_err());
    assert!(matches!(ask().await, Err(Error::Offline)));
    assert!(matches!(client.post(&base).json(&"words").send().await, Err(Error::Offline)));
    let fresh = Client::new(Duration::from_secs(5), Some(Duration::from_secs(5)));
    assert!(matches!(fresh.get(&base).send().await, Err(Error::Offline)));
    tokio::time::sleep(Duration::from_millis(200)).await;
    assert_eq!(connections.load(Ordering::SeqCst), 1, "a refused request must not open a connection");

    // A reply that is still coming in ends when the switch goes on.
    vf_net::set_offline(false);
    let mut slow = client.get(&format!("{base}/slow")).send().await.unwrap();
    let first = slow.chunk().await.unwrap().map(|c| c.to_vec());
    assert_eq!(first.as_deref(), Some(&b"o"[..]));
    let rest = tokio::spawn(async move { slow.chunk().await.map(|c| c.is_some()) });
    tokio::time::sleep(Duration::from_millis(100)).await;
    vf_net::set_offline(true);
    let ended = tokio::time::timeout(Duration::from_secs(5), rest).await.expect("the reply went on").unwrap();
    assert!(matches!(ended, Err(Error::Offline)));

    vf_net::set_offline(false);
    assert!(ask().await.is_ok(), "the switch goes both ways");
}
