mod facts;
pub mod hypr_binds;
pub mod linux_env;
pub mod overlay;
#[cfg(target_os = "linux")]
mod probe_linux;
mod report;

pub use facts::{Facts, PortalFacts, WAYLAND_GLOBALS, capabilities};
pub use report::{PasteNow, paste_row, report, report_with_binds};

use vf_core::{Capabilities, CapabilityReport, Settings};

/// Puts what is known of pasting right now into `report`.
pub fn set_paste_row(report: &mut CapabilityReport, now: &PasteNow) {
    let row = paste_row(&report.caps, now);
    if let Some(old) = report.rows.iter_mut().find(|r| r.capability == row.capability) {
        *old = row;
    }
}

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
    let mut report = report(&caps, &Settings::default());
    // Whether the desktop agreed is only known to the running app.
    let paste = PasteNow::new(PasteNow::of(&caps).works);
    set_paste_row(&mut report, &paste);
    let doctor = Doctor { report, facts };
    serde_json::to_string_pretty(&doctor).expect("doctor output serializes")
}
