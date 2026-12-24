use std::ffi::{CStr, c_char, c_void};

use anyhow::bail;
use vf_core::{AppId, InjectMethod, PasteChord, Result};

use crate::Window;
use crate::pipeline::{Desktop, Injector};

type CGEventRef = *mut c_void;
type CGEventSourceRef = *mut c_void;

const KCG_EVENT_SOURCE_STATE_HID_SYSTEM: i32 = 1;
const KCG_SESSION_EVENT_TAP: u32 = 1;
const KCG_EVENT_FLAG_MASK_COMMAND: u64 = 0x0010_0000;
const KVK_ANSI_V: u16 = 0x09;

#[link(name = "ApplicationServices", kind = "framework")]
unsafe extern "C" {
    fn CGEventSourceCreate(state: i32) -> CGEventSourceRef;
    fn CGEventCreateKeyboardEvent(source: CGEventSourceRef, key: u16, down: bool) -> CGEventRef;
    fn CGEventSetFlags(event: CGEventRef, flags: u64);
    fn CGEventPost(tap: u32, event: CGEventRef);
    fn AXIsProcessTrusted() -> bool;
}

#[link(name = "CoreFoundation", kind = "framework")]
unsafe extern "C" {
    fn CFRelease(cf: *const c_void);
}

/// Cmd+V posted at the session event tap (works under SAPO "Choose Apps", unlike the HID tap).
pub(crate) struct CgEventInjector;

impl Injector for CgEventInjector {
    fn method(&self) -> InjectMethod {
        InjectMethod::MacCgEvent
    }

    fn paste(&self, _chord: PasteChord) -> Result<()> {
        // SAFETY: plain CoreGraphics calls; every created object is released once.
        unsafe {
            if !AXIsProcessTrusted() {
                bail!("Accessibility permission not granted");
            }
            let source = CGEventSourceCreate(KCG_EVENT_SOURCE_STATE_HID_SYSTEM);
            for down in [true, false] {
                let event = CGEventCreateKeyboardEvent(source, KVK_ANSI_V, down);
                if event.is_null() {
                    if !source.is_null() {
                        CFRelease(source);
                    }
                    bail!("CGEventCreateKeyboardEvent failed");
                }
                CGEventSetFlags(event, KCG_EVENT_FLAG_MASK_COMMAND);
                CGEventPost(KCG_SESSION_EVENT_TAP, event);
                CFRelease(event);
            }
            if !source.is_null() {
                CFRelease(source);
            }
        }
        Ok(())
    }
}

#[link(name = "AppKit", kind = "framework")]
unsafe extern "C" {}

#[link(name = "objc")]
unsafe extern "C" {
    fn objc_getClass(name: *const c_char) -> *mut c_void;
    fn sel_registerName(name: *const c_char) -> *mut c_void;
    fn objc_msgSend();
}

pub(crate) struct Mac;

impl Desktop for Mac {
    /// The app in front; its windows are not told apart.
    fn focused(&self) -> Option<Window> {
        focused_app().map(|app| Window { id: app.0.clone(), app: Some(app), pid: None })
    }
}

fn focused_app() -> Option<AppId> {
    type MsgSend = unsafe extern "C" fn(*mut c_void, *mut c_void) -> *mut c_void;
    type MsgSendStr = unsafe extern "C" fn(*mut c_void, *mut c_void) -> *const c_char;
    // SAFETY: objc_msgSend is called through prototypes matching each selector; nil results are checked.
    unsafe {
        let send = std::mem::transmute::<unsafe extern "C" fn(), MsgSend>(objc_msgSend);
        let send_str = std::mem::transmute::<unsafe extern "C" fn(), MsgSendStr>(objc_msgSend);
        let class = objc_getClass(c"NSWorkspace".as_ptr());
        if class.is_null() {
            return None;
        }
        let workspace = send(class, sel_registerName(c"sharedWorkspace".as_ptr()));
        if workspace.is_null() {
            return None;
        }
        let app = send(workspace, sel_registerName(c"frontmostApplication".as_ptr()));
        if app.is_null() {
            return None;
        }
        let id = send(app, sel_registerName(c"bundleIdentifier".as_ptr()));
        if id.is_null() {
            return None;
        }
        let utf8 = send_str(id, sel_registerName(c"UTF8String".as_ptr()));
        if utf8.is_null() {
            return None;
        }
        Some(AppId(CStr::from_ptr(utf8).to_string_lossy().into_owned()))
    }
}
