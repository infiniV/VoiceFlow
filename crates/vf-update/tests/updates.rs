//! Every rule of an update against a server on this computer: who gets it, what is refused, and that whatever goes
//! wrong leaves the old program as it was.

mod common;

use common::*;
use std::sync::atomic::Ordering;
use std::time::Duration;
use vf_core::UpdateState;
use vf_update::{After, Install};

const NEW_APP: &[u8] = b"#!/bin/sh\necho the new one\n";

fn failed(state: &UpdateState, part: &str) {
    assert!(matches!(state, UpdateState::Failed { why } if why.contains(part)), "{part}: {state:?}");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_release_reaches_the_buckets_below_its_percentage() {
    let (server, signer) = (Server::start().await, Signer::new());
    server.offer(&signer, "2.1.0", 10, NEW_APP);
    let (first, later) = (Copy::new(&server, &signer, 5), Copy::new(&server, &signer, 50));
    first.up.run(false).await;
    later.up.run(false).await;
    assert_eq!(first.state(), ready("2.1.0"));
    assert_eq!(later.state(), UpdateState::Idle);
    assert_eq!(server.count("/file"), 1);
    later.is_untouched();

    // The edges: at 10 percent, 10 of the 100 numbers.
    for (bucket, gets) in [(0, true), (9, true), (10, false), (99, false)] {
        let copy = Copy::new(&server, &signer, bucket);
        copy.up.run(false).await;
        assert_eq!(copy.state() == ready("2.1.0"), gets, "{bucket}");
    }

    // "Check now" gets it whatever the number is.
    later.up.run(true).await;
    assert_eq!(later.state(), ready("2.1.0"));
    assert_eq!(later.up.install(true).unwrap(), After::Restart);
    assert_eq!(std::fs::read(later.program()).unwrap(), NEW_APP);
}

#[tokio::test(flavor = "multi_thread")]
async fn zero_percent_stops_everybody_also_who_has_it_ready() {
    let (server, signer) = (Server::start().await, Signer::new());
    server.offer(&signer, "2.1.0", 0, NEW_APP);
    let copy = Copy::new(&server, &signer, 0);
    copy.up.run(false).await;
    assert_eq!(copy.state(), UpdateState::Idle);
    copy.up.run(true).await;
    assert_eq!(copy.state(), UpdateState::Nothing);
    assert_eq!(server.count("/file"), 0);
    copy.is_untouched();

    server.offer(&signer, "2.1.0", 100, NEW_APP);
    copy.up.run(false).await;
    assert_eq!(copy.state(), ready("2.1.0"));
    server.offer(&signer, "2.1.0", 0, NEW_APP);
    copy.up.run(false).await;
    copy.is_untouched();
    // It can go on after that.
    server.offer(&signer, "2.1.1", 100, NEW_APP);
    copy.up.run(false).await;
    assert_eq!(copy.state(), ready("2.1.1"));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_wrong_signature_is_refused() {
    let (server, signer, other) = (Server::start().await, Signer::new(), Signer::new());
    let copy = Copy::new(&server, &signer, 5);
    let good = server.manifest(&signer, "2.1.0", 100, NEW_APP);
    let mut doc: serde_json::Value = serde_json::from_str(&good).unwrap();
    // Somebody else's key; the right key over another text; no signature.
    doc["release"] = doc["release"].as_str().unwrap().replace("2.1.0", "9.9.9").into();
    let changed = doc.to_string();
    doc["signature"] = "".into();
    for bad in [server.manifest(&other, "2.1.0", 100, NEW_APP), changed, doc.to_string()] {
        server.offer(&signer, "2.1.0", 100, NEW_APP);
        server.body("/stable.json", bad);
        copy.up.run(true).await;
        failed(&copy.state(), "not signed by VoiceFlow");
        assert_eq!(copy.up.last_check(), None, "an answer that can't be used is no check");
        copy.is_untouched();
    }
    assert_eq!(server.count("/file"), 0);
    // None of it counts as seen: the real one still goes in.
    server.offer(&signer, "2.1.0", 100, NEW_APP);
    copy.up.run(true).await;
    assert_eq!(copy.state(), ready("2.1.0"));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_file_that_is_not_the_signed_one_is_thrown_away() {
    let (server, signer) = (Server::start().await, Signer::new());
    let copy = Copy::new(&server, &signer, 5);
    server.offer(&signer, "2.1.0", 100, NEW_APP);
    let mut other = NEW_APP.to_vec();
    other[20] ^= 1;
    server.body("/file", other);
    copy.up.run(true).await;
    failed(&copy.state(), "thrown away");
    copy.is_untouched();
    let left: Vec<_> = std::fs::read_dir(copy.tmp.path().join("updates")).unwrap().collect();
    assert_eq!(left.len(), 1, "only the state file: {left:?}");

    // One that goes on and on is cut where it should have ended.
    server.serve("/file", Reply { body: vec![7; 64 << 20], pause: Duration::from_millis(1), ..Default::default() });
    copy.up.run(true).await;
    failed(&copy.state(), "thrown away");
    copy.is_untouched();
}

#[tokio::test(flavor = "multi_thread")]
async fn an_older_version_and_a_replayed_list_are_refused() {
    let (server, signer) = (Server::start().await, Signer::new());
    let copy = Copy::new(&server, &signer, 5);
    for version in ["1.9.0", "2.0.0", "2.0.0-beta.1"] {
        server.offer(&signer, version, 100, NEW_APP);
        copy.up.run(true).await;
        assert_eq!(copy.state(), UpdateState::Nothing, "{version}");
        copy.is_untouched();
    }
    // A test version is nothing for somebody who does not have one.
    server.offer(&signer, "2.1.0-beta.1", 100, NEW_APP);
    copy.up.run(true).await;
    assert_eq!(copy.state(), UpdateState::Nothing);
    server.offer(&signer, "2.0.1", 1, NEW_APP);
    copy.up.run(false).await;
    assert_eq!(copy.state(), UpdateState::Idle, "a test version is not what later lists are measured by");

    // 2.1.0 was stopped and 2.1.1 is out. The old list for 2.1.0, still signed and at 100 percent, comes again.
    server.offer(&signer, "2.1.0", 100, NEW_APP);
    let old = server.manifest(&signer, "2.1.0", 100, NEW_APP);
    server.offer(&signer, "2.1.1", 1, NEW_APP);
    copy.up.run(false).await;
    assert_eq!(copy.state(), UpdateState::Idle);
    server.body("/stable.json", old);
    copy.up.run(true).await;
    failed(&copy.state(), "older");
    copy.is_untouched();
    // Also after a restart.
    let again = Copy::open(copy.tmp.path(), &server.url, &signer, copy.app.clone(), "2.0.0", None);
    again.run(true).await;
    failed(&again.state(), "older");
    assert_eq!(server.count("/file"), 0);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_broken_or_huge_list_does_nothing() {
    let (server, signer) = (Server::start().await, Signer::new());
    let copy = Copy::new(&server, &signer, 5);
    let good = server.manifest(&signer, "2.1.0", 100, NEW_APP);
    let signed = |release: &str| {
        serde_json::json!({ "release": release, "signature": signer.sign(release), "rollout": { "percent": 100 } })
            .to_string()
    };
    let broken = [
        String::new(),
        "{".into(),
        "null".into(),
        "<html>".into(),
        good[..good.len() / 2].into(),
        good.replace("\"percent\":100", "\"percent\":101"),
        good.replace("\"percent\":100", "\"percent\":-1"),
        good.replace("\"percent\":100", "\"percent\":\"all\""),
        good.replace("rollout", "rollin"),
        signed("[]"),
        signed(r#"{"version":"new","files":{}}"#),
        signed(&format!(r#"{{"version":"2.1.0","files":{{"{PLATFORM}":{{"url":"","sha256":"","size":0}}}}}}"#)),
    ];
    for bad in broken {
        server.body("/stable.json", bad.clone());
        copy.up.run(true).await;
        failed(&copy.state(), "could not be read");
        copy.is_untouched();
        // Nobody asked: nothing is said.
        copy.up.run(false).await;
        assert_eq!(copy.state(), UpdateState::Idle, "{bad}");
    }
    let slow = Reply { body: vec![b' '; 64 << 20], pause: Duration::from_millis(5), ..Default::default() };
    server.serve("/stable.json", slow);
    let started = std::time::Instant::now();
    copy.up.run(true).await;
    failed(&copy.state(), "could not be read");
    assert!(started.elapsed() < Duration::from_secs(5), "it read on: {:?}", started.elapsed());
    server.served.replies.lock().unwrap().clear();
    copy.up.run(true).await;
    failed(&copy.state(), "did not answer");
    copy.is_untouched();
}

#[tokio::test(flavor = "multi_thread")]
async fn a_download_that_is_cut_off_changes_nothing_and_goes_on_from_there() {
    let (server, signer) = (Server::start().await, Signer::new());
    let copy = Copy::new(&server, &signer, 5);
    let file: Vec<u8> = (0..300_000u32).map(|i| (i % 251) as u8).collect();
    server.offer(&signer, "2.1.0", 100, &file);
    // Every connection breaks before a byte comes, so it gives up.
    server.serve("/file", Reply { body: file.clone(), cut: Some(0), ..Default::default() });
    copy.up.run(true).await;
    failed(&copy.state(), "cut off");
    copy.is_untouched();
    // Now each one brings 100,000.
    let before = server.count("/file");
    server.serve("/file", Reply { body: file.clone(), cut: Some(100_000), ..Default::default() });
    copy.up.run(true).await;
    assert_eq!(copy.state(), ready("2.1.0"));
    assert_eq!(server.count("/file") - before, 3);
    copy.up.install(true).unwrap();
    assert_eq!(std::fs::read(copy.program()).unwrap(), file);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_dictation_holds_the_check_and_the_download() {
    let (server, signer) = (Server::start().await, Signer::new());
    let copy = Copy::new(&server, &signer, 5);
    let file = vec![42u8; 4 << 20];
    server.offer(&signer, "2.1.0", 100, &file);
    server.serve("/file", Reply { body: file.clone(), pause: Duration::from_millis(5), ..Default::default() });
    copy.app.busy.store(true, Ordering::SeqCst);
    let up = copy.up.clone();
    let run = tokio::spawn(async move { up.run(false).await });
    tokio::time::sleep(Duration::from_millis(400)).await;
    assert_eq!(copy.state(), UpdateState::Waiting);
    assert!(server.served.asked.lock().unwrap().is_empty(), "not even the list during a dictation");

    copy.app.busy.store(false, Ordering::SeqCst);
    until("some of it", || matches!(copy.state(), UpdateState::Downloading { done, .. } if done > 0)).await;
    copy.app.busy.store(true, Ordering::SeqCst);
    until("a pause", || matches!(copy.state(), UpdateState::Downloading { paused: true, .. })).await;
    let part = || {
        let files = std::fs::read_dir(copy.tmp.path().join("updates")).unwrap();
        let part = files.map(|e| e.unwrap()).find(|e| e.path().extension().is_some_and(|x| x == "part"));
        part.map_or(0, |p| p.metadata().unwrap().len())
    };
    let (had, asked) = (part(), server.count("/file"));
    assert!(had > 0 && had < file.len() as u64);
    tokio::time::sleep(Duration::from_millis(600)).await;
    assert_eq!((part(), server.count("/file")), (had, asked), "it went on during the dictation");
    copy.app.busy.store(false, Ordering::SeqCst);
    tokio::time::timeout(Duration::from_secs(20), run).await.unwrap().unwrap();
    assert_eq!(copy.state(), ready("2.1.0"));
    assert_eq!(server.count("/file"), asked + 1, "it went on where it was");

    copy.app.busy.store(true, Ordering::SeqCst);
    assert!(copy.up.install(true).unwrap_err().to_string().contains("is still"));
    assert_eq!(std::fs::read(copy.program()).unwrap(), OLD_APP);
    copy.app.busy.store(false, Ordering::SeqCst);
    copy.up.install(true).unwrap();
    assert_eq!(std::fs::read(copy.program()).unwrap(), file);
}

#[cfg(target_os = "linux")]
#[tokio::test(flavor = "multi_thread")]
async fn a_full_disk_changes_nothing() {
    let (server, signer) = (Server::start().await, Signer::new());
    let copy = Copy::new(&server, &signer, 5);
    server.offer(&signer, "2.1.0", 100, NEW_APP);
    // Every write to /dev/full ends with the error of a full disk.
    let part = copy.tmp.path().join("updates").join(format!("{}.part", &sha256(NEW_APP)[..16]));
    std::os::unix::fs::symlink("/dev/full", &part).unwrap();
    copy.up.run(true).await;
    failed(&copy.state(), "not enough room");
    copy.is_untouched();
    // Room again.
    std::fs::remove_file(&part).ok();
    copy.up.run(true).await;
    assert_eq!(copy.state(), ready("2.1.0"));
}

#[cfg(unix)]
#[tokio::test(flavor = "multi_thread")]
async fn a_swap_that_fails_leaves_the_old_program_and_can_be_tried_again() {
    use std::os::unix::fs::PermissionsExt;
    let (server, signer) = (Server::start().await, Signer::new());
    let copy = Copy::new(&server, &signer, 5);
    server.offer(&signer, "2.1.0", 100, NEW_APP);
    copy.up.run(false).await;
    // The folder of the program can't be written to.
    let mode = |m| std::fs::set_permissions(copy.tmp.path(), std::fs::Permissions::from_mode(m)).unwrap();
    mode(0o500);
    if std::fs::write(copy.tmp.path().join("probe"), "").is_err() {
        assert!(copy.up.install(true).is_err());
        assert_eq!(std::fs::read(copy.program()).unwrap(), OLD_APP);
        assert_eq!(copy.state(), ready("2.1.0"));
    }
    mode(0o700);
    // What waits was changed after the check.
    let waiting = copy.tmp.path().join("updates/voiceflow-2.1.0.AppImage");
    std::fs::write(&waiting, b"#!/bin/sh\necho something else").unwrap();
    assert!(copy.up.install(true).unwrap_err().to_string().contains("thrown away"));
    copy.is_untouched();

    copy.up.run(false).await;
    // The program is started through a link, as launchers do.
    copy.up.install(true).unwrap();
    assert_eq!(std::fs::read(copy.program()).unwrap(), NEW_APP);
    assert_eq!(copy.program().metadata().unwrap().permissions().mode() & 0o777, 0o750, "who may run it stays");
    assert!(!waiting.exists());
    assert_eq!(copy.state(), UpdateState::Idle);
}

#[tokio::test(flavor = "multi_thread")]
async fn what_is_ready_is_still_ready_after_a_restart_and_gone_after_the_update() {
    let (server, signer) = (Server::start().await, Signer::new());
    let copy = Copy::new(&server, &signer, 5);
    server.offer(&signer, "2.1.0", 100, NEW_APP);
    copy.up.run(false).await;
    let open = |version| Copy::open(copy.tmp.path(), &server.url, &signer, copy.app.clone(), version, None);
    let again = open("2.0.0");
    assert_eq!((again.state(), again.last_check()), (ready("2.1.0"), copy.up.last_check()));
    assert!(again.last_check().is_some());
    // Another key can't vouch for it.
    let other = Copy::open(copy.tmp.path(), &server.url, &Signer::new(), copy.app.clone(), "2.0.0", None);
    assert_eq!(other.state(), UpdateState::Idle);
    // Somebody installed it by hand.
    copy.up.run(false).await;
    assert_eq!(open("2.1.0").state(), UpdateState::Idle);
    let left: Vec<_> = std::fs::read_dir(copy.tmp.path().join("updates")).unwrap().collect();
    assert_eq!(left.len(), 1, "{left:?}");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_copy_that_cannot_replace_itself_only_says_so() {
    let (server, signer) = (Server::start().await, Signer::new());
    let copy = Copy::new(&server, &signer, 5);
    let open = || Copy::open(copy.tmp.path(), &server.url, &signer, copy.app.clone(), "2.0.0", Some(Install::ByHand));
    let up = open();
    server.offer(&signer, "2.1.0", 10, NEW_APP);
    up.run(false).await;
    let want = UpdateState::Available {
        version: "2.1.0".into(),
        link: "https://github.com/infiniV/VoiceFlow/releases/tag/v2.1.0".into(),
    };
    assert_eq!(up.state(), want);
    assert_eq!(open().state(), want, "after a restart");
    server.offer(&signer, "2.1.0", 0, NEW_APP);
    up.run(false).await;
    assert_eq!((up.state(), open().state()), (UpdateState::Idle, UpdateState::Idle));
    assert_eq!(server.count("/file"), 0);
}

#[tokio::test(flavor = "multi_thread")]
async fn the_request_is_the_same_for_every_copy() {
    let (server, signer) = (Server::start().await, Signer::new());
    server.offer(&signer, "2.0.0", 100, NEW_APP);
    for bucket in [5, 50] {
        Copy::new(&server, &signer, bucket).up.run(bucket == 50).await;
    }
    let asked = server.served.asked.lock().unwrap();
    assert_eq!(asked.len(), 2);
    assert_eq!(asked[0], asked[1]);
    let names: Vec<String> =
        asked[0].lines().skip(1).filter_map(|l| Some(l.split_once(':')?.0.to_ascii_lowercase())).collect();
    assert!(names.iter().all(|n| ["accept", "host", "user-agent"].contains(&n.as_str())), "{names:?}");
}

#[test]
fn a_number_is_drawn_once_and_kept() {
    let signer = Signer::new();
    let mut seen = std::collections::BTreeSet::new();
    for _ in 0..200 {
        let tmp = tempfile::tempdir().unwrap();
        let bucket = || {
            Copy::open(tmp.path(), "http://127.0.0.1:9", &signer, Default::default(), "2.0.0", None);
            let text = std::fs::read_to_string(tmp.path().join("updates/state.json")).unwrap();
            serde_json::from_str::<serde_json::Value>(&text).unwrap()["bucket"].as_u64().unwrap()
        };
        let first = bucket();
        assert_eq!(bucket(), first);
        assert!(first < 100);
        seen.insert(first);
    }
    assert!(seen.len() > 50, "200 draws gave only {seen:?}");
}

#[tokio::test(flavor = "multi_thread")]
async fn stopping_ends_a_download_at_once_and_forgetting_leaves_nothing() {
    let (server, signer) = (Server::start().await, Signer::new());
    let copy = Copy::new(&server, &signer, 5);
    let file = vec![1u8; 4 << 20];
    server.offer(&signer, "2.1.0", 100, &file);
    server.serve("/file", Reply { body: file, pause: Duration::from_millis(20), ..Default::default() });
    for forget in [false, true] {
        let up = copy.up.clone();
        let run = tokio::spawn(async move { up.run(true).await });
        until("some of it", || matches!(copy.state(), UpdateState::Downloading { done, .. } if done > 0)).await;
        if forget {
            copy.up.forget().await;
        } else {
            copy.up.stop();
        }
        tokio::time::timeout(Duration::from_secs(2), run).await.unwrap().unwrap();
        assert_eq!(copy.state(), UpdateState::Idle);
    }
    assert!(!copy.tmp.path().join("updates").exists());
    assert_eq!(copy.up.last_check(), None);
    // "Erase everything" goes on after this. A check in between would write the file again.
    assert!(!copy.up.due());
}
