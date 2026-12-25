//! The switch is one for the whole program, so this test has a program of its own.

mod common;

use common::*;
use std::time::Duration;
use vf_core::UpdateState;

#[tokio::test(flavor = "multi_thread")]
async fn staying_offline_stops_the_check_and_a_download_under_way() {
    let (server, signer) = (Server::start().await, Signer::new());
    let copy = Copy::new(&server, &signer, 5);
    let file = vec![1u8; 4 << 20];
    server.offer(&signer, "2.1.0", 100, &file);
    vf_net::set_offline(true);
    for asked in [false, true] {
        copy.up.run(asked).await;
    }
    assert!(matches!(copy.state(), UpdateState::Failed { why } if why.contains("Stay offline")));
    assert!(server.served.asked.lock().unwrap().is_empty());

    vf_net::set_offline(false);
    server.serve("/file", Reply { body: file, pause: Duration::from_millis(20), ..Default::default() });
    let up = copy.up.clone();
    let run = tokio::spawn(async move { up.run(false).await });
    until("some of it", || matches!(copy.state(), UpdateState::Downloading { done, .. } if done > 0)).await;
    vf_net::set_offline(true);
    tokio::time::timeout(Duration::from_secs(2), run).await.unwrap().unwrap();
    let asked = server.count("/file");
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert_eq!((copy.state(), server.count("/file")), (UpdateState::Idle, asked));
    copy.is_untouched();
}
