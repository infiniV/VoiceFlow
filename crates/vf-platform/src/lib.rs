mod facts;
pub mod hypr_binds;
pub mod linux_env;
pub mod overlay;
#[cfg(target_os = "linux")]
mod probe_linux;
mod report;

pub use facts::{Facts, PortalFacts, WAYLAND_GLOBALS, capabilities};
pub use report::{Live, PasteNow, paste_row, report, report_live};

use vf_core::{Capabilities, CapabilityReport, Settings};

/// The seven probe steps of research 04 §2.1. Under 50 ms, never prompts.
pub fn probe() -> Capabilities {
    probe_facts().1
}

/// The raw facts behind [`probe`], for `voiceflow doctor`.
pub fn probe_facts() -> (Option<Facts>, Capabilities) {
    #[cfg(target_os = "linux")]
    {
        let facts = probe_linux::facts();
        let caps = capabilities(&facts, cfg!(feature = "layer-shell"));
        (Some(facts), caps)
    }
    #[cfg(target_os = "macos")]
    {
        (None, facts::macos(macos_trusted()))
    }
    #[cfg(target_os = "windows")]
    {
        (None, facts::windows())
    }
}

#[cfg(target_os = "macos")]
fn macos_trusted() -> bool {
    #[link(name = "ApplicationServices", kind = "framework")]
    unsafe extern "C" {
        fn AXIsProcessTrusted() -> u8;
    }
    // SAFETY: AXIsProcessTrusted takes no arguments and only reads the TCC state of this process.
    unsafe { AXIsProcessTrusted() != 0 }
}

/// `voiceflow doctor --json`: a `CapabilityReport` (`caps`, `rows`) plus the raw `facts` on Linux.
pub fn doctor_json() -> String {
    #[derive(serde::Serialize)]
    struct Doctor {
        #[serde(flatten)]
        report: CapabilityReport,
        facts: Option<Facts>,
    }
    let (facts, caps) = probe_facts();
    let settings = Settings::default();
    // The doctor asks for no key, so it says what these facts promise.
    let route = facts.as_ref().zip(settings.hotkeys.hold.as_ref()).and_then(|(f, hold)| f.hold_route(hold));
    let reach = vf_input::Reach { route, ..Default::default() };
    // Whether the desktop agreed to pasting is only known to the running app.
    let paste = Some(PasteNow::new(PasteNow::of(&caps).works));
    let live = Live { binds: None, reach, paste };
    let doctor = Doctor { report: report_live(&caps, &settings, &live), facts };
    serde_json::to_string_pretty(&doctor).expect("doctor output serializes")
}
