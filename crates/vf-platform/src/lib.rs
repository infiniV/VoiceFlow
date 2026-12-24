#![allow(unused_variables, dead_code)] // W0 stub: U1.platform removes this.
//! Capability probe and report, `voiceflow doctor`, the WebKit env policy and overlay surface styling.

use vf_core::{Capabilities, CapabilityReport, Settings};

/// The seven probe steps of research 04 §2.1. Under 50 ms, never prompts.
pub fn probe() -> Capabilities {
    todo!()
}

/// One row per capability, with a concrete `Fix` for each missing one.
pub fn report(caps: &Capabilities, settings: &Settings) -> CapabilityReport {
    todo!()
}

/// `voiceflow doctor --json`.
pub fn doctor_json() -> String {
    todo!()
}

pub mod linux_env {
    /// WebKitGTK renderer policy (research 03 §9.1). Call first in `main`, before any thread or GTK init.
    /// WebKitGTK >= 2.54 gets `WEBKIT_DMABUF_RENDERER_FORCE_SHM=1`, older gets `WEBKIT_DISABLE_DMABUF_RENDERER=1`.
    /// A value the user already set for either variable is left alone.
    pub fn apply() {
        #[cfg(target_os = "linux")]
        {
            const KEYS: [&str; 2] = ["WEBKIT_DMABUF_RENDERER_FORCE_SHM", "WEBKIT_DISABLE_DMABUF_RENDERER"];
            if KEYS.iter().any(|k| std::env::var_os(k).is_some()) {
                return;
            }
            // SAFETY: these return constants of the linked library and need no GTK init.
            let (major, minor) =
                unsafe { (webkit2gtk_sys::webkit_get_major_version(), webkit2gtk_sys::webkit_get_minor_version()) };
            let key = if (major, minor) >= (2, 54) { KEYS[0] } else { KEYS[1] };
            // SAFETY: called from `main` before any other thread exists.
            unsafe { std::env::set_var(key, "1") };
        }
    }
}

pub mod overlay {
    use vf_core::Result;

    /// Layer-shell overlay layer, `KeyboardMode::None`, anchored bottom with margin 100, empty input region, on the
    /// monitor under the cursor (research 03 §9.5–7). Must run before the window is first shown.
    #[cfg(target_os = "linux")]
    pub fn style_linux(window: &gtk::ApplicationWindow, monitor: Option<&gtk::gdk::Monitor>) -> Result<()> {
        todo!()
    }

    /// Non-activating panel at all levels.
    pub fn style_macos(ns_window: *mut std::ffi::c_void) -> Result<()> {
        todo!()
    }

    /// `WS_EX_NOACTIVATE | WS_EX_TOPMOST | WS_EX_TRANSPARENT`.
    pub fn style_windows(hwnd: isize) -> Result<()> {
        todo!()
    }
}
