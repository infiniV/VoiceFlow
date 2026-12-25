//! The Metal code of the speech engine asks which macOS it runs on through a function of clang's own runtime. rustc links
//! without that runtime, so name it here.
use std::process::Command;

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("macos") {
        return;
    }
    let out = Command::new("xcrun").args(["clang", "--print-resource-dir"]).output().expect("xcrun clang");
    println!("cargo:rustc-link-search=native={}/lib/darwin", String::from_utf8_lossy(&out.stdout).trim());
    println!("cargo:rustc-link-lib=static:-bundle=clang_rt.osx");
}
