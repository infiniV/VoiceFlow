use std::path::{Path, PathBuf};
use std::{env, fs};

fn main() {
    ship_transcribe_libs();
    tauri_build::build()
}

/// With the `vulkan` feature transcribe.cpp is a shared library plus runtime-loaded backend modules. Copy them beside
/// the built executable (dev and e2e runs) and into `transcribe-libs/` (bundle resources, see
/// `tauri.vulkan.conf.json`), and point the executable's rpath at both layouts. A static build sets neither variable.
fn ship_transcribe_libs() {
    println!("cargo:rerun-if-env-changed=DEP_TRANSCRIBE_CPP_RUNTIME_DIR");
    println!("cargo:rerun-if-env-changed=DEP_TRANSCRIBE_CPP_MODULE_DIR");
    let Some(runtime) = env::var_os("DEP_TRANSCRIBE_CPP_RUNTIME_DIR") else { return };
    let manifest = PathBuf::from(env::var("CARGO_MANIFEST_DIR").unwrap());
    let out = PathBuf::from(env::var("OUT_DIR").unwrap());
    // Cargo has had both <profile>/build/<pkg>/out and <profile>/build/<pkg>/<hash>/out.
    let build = out.ancestors().find(|p| p.ends_with("build")).expect("OUT_DIR is under <profile>/build");
    let exe_dir = build.parent().expect("<profile>").to_path_buf();
    let dests = [manifest.join("transcribe-libs"), exe_dir];
    let mut dirs = vec![PathBuf::from(runtime)];
    dirs.extend(env::var_os("DEP_TRANSCRIBE_CPP_MODULE_DIR").map(PathBuf::from));
    for dest in &dests {
        fs::create_dir_all(dest).unwrap();
        let copied: usize = dirs.iter().map(|d| copy_libs(d, dest)).sum();
        assert!(copied > 0, "no transcribe.cpp libraries found in {dirs:?}");
    }
    if env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("linux") {
        println!("cargo:rustc-link-arg-bins=-Wl,-rpath,$ORIGIN:$ORIGIN/../lib/voiceflow:$ORIGIN/../lib/VoiceFlow");
    }
}

/// Matches by name so Linux SONAME links (`libfoo.so.0`) are copied as real files.
fn copy_libs(src: &Path, dest: &Path) -> usize {
    let mut n = 0;
    for entry in fs::read_dir(src).unwrap_or_else(|e| panic!("read {}: {e}", src.display())) {
        let path = entry.unwrap().path();
        let name = path.file_name().and_then(|s| s.to_str()).unwrap_or_default().to_string();
        if name.ends_with(".dll") || name.ends_with(".dylib") || name.ends_with(".so") || name.contains(".so.") {
            fs::copy(&path, dest.join(&name)).unwrap();
            n += 1;
        }
    }
    n
}
