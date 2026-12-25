//! A system without certificates. Where they are is read from the environment, so the test runs itself again with that set.
#![cfg(target_os = "linux")]

use std::process::Command;
use std::time::Duration;

const CHILD: &str = "VF_TEST_NO_CERTIFICATES";

#[test]
fn a_system_without_certificates_still_gets_a_client() {
    if std::env::var_os(CHILD).is_some() {
        vf_net::Client::new(Duration::from_secs(1), None);
        return;
    }
    let out = Command::new(std::env::current_exe().unwrap())
        .env(CHILD, "1")
        .env("SSL_CERT_FILE", "/dev/null")
        .env("SSL_CERT_DIR", "/var/empty/none")
        .output()
        .unwrap();
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stdout));
}
