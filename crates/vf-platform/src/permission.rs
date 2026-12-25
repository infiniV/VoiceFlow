//! The macOS permission to hear and press keys. It can come and go while the app runs, so it is looked at again and again.

use std::time::Duration;
use vf_core::Capabilities;

/// How often it is looked at.
pub const LOOK_EVERY: Duration = Duration::from_secs(2);
/// Looks between two attempts to start the key. macOS can say yes a moment before it lets the key through.
const RETRY_AFTER: u32 = 5;

/// What one look asks for.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Step {
    /// The permission came or went: tell the pages.
    pub changed: bool,
    /// Try to start the key.
    pub start: bool,
}

/// Turns looks at the permission into steps.
#[derive(Debug)]
pub struct Watch {
    allowed: bool,
    wait: u32,
}

impl Watch {
    /// `allowed`: what the first attempt, which the app makes at its start, was told.
    pub fn new(allowed: bool) -> Watch {
        Watch { allowed, wait: RETRY_AFTER }
    }

    /// `running`: the key has a listener. handy-keys pauses that one by itself while the permission is gone.
    pub fn look(&mut self, allowed: bool, running: bool) -> Step {
        let changed = allowed != self.allowed;
        self.allowed = allowed;
        self.wait = if changed { 0 } else { self.wait.saturating_sub(1) };
        let start = allowed && !running && self.wait == 0;
        if start {
            self.wait = RETRY_AFTER;
        }
        Step { changed, start }
    }
}

/// Whether macOS lets this process hear and press keys. `None` where there is no such permission.
pub fn allowed() -> Option<bool> {
    #[cfg(target_os = "macos")]
    {
        #[link(name = "ApplicationServices", kind = "framework")]
        unsafe extern "C" {
            fn AXIsProcessTrusted() -> u8;
        }
        // SAFETY: AXIsProcessTrusted takes no arguments and only reads the permission of this process.
        Some(unsafe { AXIsProcessTrusted() != 0 })
    }
    #[cfg(not(target_os = "macos"))]
    None
}

/// `start` with the permission as it is now.
pub fn now(start: &Capabilities) -> Capabilities {
    with(start, allowed())
}

fn with(start: &Capabilities, allowed: Option<bool>) -> Capabilities {
    match allowed.map(crate::macos) {
        Some(mac) => Capabilities { hotkey: mac.hotkey, inject: mac.inject, ..start.clone() },
        None => start.clone(),
    }
}

/// The address of a page of Privacy & Security, for the pages a [`vf_core::Fix`] names. Apple has never documented these
/// addresses, so the text beside the button always says where to look as well.
fn settings_url(pane: &str) -> Option<String> {
    ["Privacy_Accessibility", "Privacy_ScreenCapture"]
        .contains(&pane)
        .then(|| format!("x-apple.systempreferences:com.apple.preference.security?{pane}"))
}

/// Opens System Settings at `pane`.
pub fn open_settings(pane: &str) -> vf_core::Result<()> {
    let url = settings_url(pane).ok_or_else(|| anyhow::anyhow!("no such settings page: {pane}"))?;
    anyhow::ensure!(cfg!(target_os = "macos"), "only macOS has {url}");
    #[cfg(target_os = "macos")]
    if pane == "Privacy_Accessibility" {
        ask();
    }
    let opened = std::process::Command::new("/usr/bin/open").arg(&url).status()?;
    anyhow::ensure!(opened.success(), "open {url}: {opened}");
    Ok(())
}

/// Has macOS put VoiceFlow on its list, where the user turns it on.
#[cfg(target_os = "macos")]
fn ask() {
    use std::ffi::c_void;
    type Ref = *const c_void;
    #[link(name = "ApplicationServices", kind = "framework")]
    unsafe extern "C" {
        static kAXTrustedCheckOptionPrompt: Ref;
        fn AXIsProcessTrustedWithOptions(options: Ref) -> u8;
    }
    #[link(name = "CoreFoundation", kind = "framework")]
    unsafe extern "C" {
        static kCFBooleanTrue: Ref;
        static kCFTypeDictionaryKeyCallBacks: c_void;
        static kCFTypeDictionaryValueCallBacks: c_void;
        fn CFDictionaryCreate(
            allocator: Ref,
            keys: *const Ref,
            values: *const Ref,
            count: isize,
            key_calls: *const c_void,
            value_calls: *const c_void,
        ) -> Ref;
        fn CFRelease(cf: Ref);
    }
    // SAFETY: one key and one value, both constants of the system; the dictionary copies the arrays and is released once.
    unsafe {
        let (keys, values) = ([kAXTrustedCheckOptionPrompt], [kCFBooleanTrue]);
        let options = CFDictionaryCreate(
            std::ptr::null(),
            keys.as_ptr(),
            values.as_ptr(),
            1,
            &raw const kCFTypeDictionaryKeyCallBacks,
            &raw const kCFTypeDictionaryValueCallBacks,
        );
        if !options.is_null() {
            AXIsProcessTrustedWithOptions(options);
            CFRelease(options);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const REST: Step = Step { changed: false, start: false };

    #[test]
    fn the_key_starts_once_the_permission_is_given() {
        let mut w = Watch::new(false);
        assert!((0..100).all(|_| w.look(false, false) == REST));
        assert_eq!(w.look(true, false), Step { changed: true, start: true });
        assert!((0..100).all(|_| w.look(true, true) == REST), "it runs, so nothing is left to do");
    }

    #[test]
    fn a_start_that_fails_is_tried_again_but_not_on_every_look() {
        let mut w = Watch::new(false);
        let starts = (0..11).filter(|_| w.look(true, false).start).count();
        assert_eq!(starts, 3, "at looks 0, 5 and 10");
    }

    #[test]
    fn the_apps_own_first_attempt_is_not_doubled() {
        let mut w = Watch::new(true);
        assert_eq!(w.look(true, false), REST);
    }

    #[test]
    fn the_pages_hear_when_it_goes_and_the_listener_is_kept() {
        let mut w = Watch::new(true);
        assert_eq!(w.look(false, true), Step { changed: true, start: false });
        assert_eq!(w.look(false, true), REST);
        assert_eq!(w.look(true, true), Step { changed: true, start: false });
    }

    #[test]
    fn capabilities_follow_the_permission() {
        let start = crate::macos(false);
        assert!(with(&start, Some(false)).hotkey.is_empty());
        assert_eq!(with(&start, Some(true)), crate::macos(true));
        let windows = crate::windows();
        assert_eq!(with(&windows, None), windows);
    }

    #[test]
    fn only_the_pages_we_name_are_opened() {
        assert!(settings_url("Privacy_Accessibility").unwrap().ends_with("security?Privacy_Accessibility"));
        assert_eq!(settings_url("Privacy_Accessibility -a Terminal"), None);
        for allowed in [false, true] {
            let report = crate::report(&crate::macos(allowed), &Default::default());
            for row in report.rows {
                if let Some(vf_core::Fix::OpenSettings { pane, .. }) = row.fix {
                    assert!(settings_url(&pane).is_some(), "{pane}");
                }
            }
        }
    }
}
