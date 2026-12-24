//! `hypr_binds::query` against a fake `hyprctl` on PATH. Its own test binary: it sets process environment.
#![cfg(unix)]

use std::os::unix::fs::PermissionsExt;
use vf_platform::hypr_binds::{HoldBinds, KeyUp, query};

#[test]
fn query_reads_output_larger_than_a_pipe_buffer() {
    // The live output (229 binds) is over 64 KB; waiting for exit before reading deadlocked into the timeout.
    let dir = std::env::temp_dir().join(format!("vf-hyprctl-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let filler: Vec<String> = (0..2000)
        .map(|i| format!(r#"{{"release": false, "key": "k{i}", "description": "filler bind number {i}", "dispatcher": "__lua", "arg": "{i}"}}"#))
        .collect();
    let json = format!(
        "[{},{}]",
        filler.join(","),
        r#"{"release": false, "description": "NAME: hold to dictate", "dispatcher": "__lua", "arg": "1"},
           {"release": true, "description": "NAME: release", "dispatcher": "__lua", "arg": "2"}"#
            .replace("NAME", vf_core::Profile::current().name)
    );
    assert!(json.len() > 128 * 1024);
    std::fs::write(dir.join("binds.json"), &json).unwrap();
    let script = dir.join("hyprctl");
    std::fs::write(&script, format!("#!/bin/sh\ncat '{}'\n", dir.join("binds.json").display())).unwrap();
    std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).unwrap();
    // SAFETY: this test binary has a single test, so no other thread reads the environment concurrently.
    unsafe {
        std::env::set_var("PATH", format!("{}:{}", dir.display(), std::env::var("PATH").unwrap_or_default()));
        std::env::set_var("HYPRLAND_INSTANCE_SIGNATURE", "fake");
    }
    let started = std::time::Instant::now();
    assert_eq!(query(), Some(HoldBinds { press: true, release: KeyUp::Always }));
    assert!(started.elapsed().as_millis() < 500, "query hit its timeout");
    let _ = std::fs::remove_dir_all(&dir);
}
