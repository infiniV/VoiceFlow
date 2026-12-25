use std::ffi::{CStr, c_char, c_void};
use std::sync::mpsc::{SyncSender, sync_channel};
use std::time::Duration;

use anyhow::bail;
use vf_core::{AppId, InjectMethod, PasteChord, Result};

use crate::Window;
use crate::layout::{US_V, v_key};
use crate::pipeline::{Desktop, Injector};

type CGEventRef = *mut c_void;
type CGEventSourceRef = *mut c_void;

const KCG_EVENT_SOURCE_STATE_HID_SYSTEM: i32 = 1;
const KCG_SESSION_EVENT_TAP: u32 = 1;
const KCG_EVENT_FLAG_MASK_COMMAND: u64 = 0x0010_0000;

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
            let v = v_key_now();
            let source = CGEventSourceCreate(KCG_EVENT_SOURCE_STATE_HID_SYSTEM);
            for down in [true, false] {
                let event = CGEventCreateKeyboardEvent(source, v, down);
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

#[link(name = "Carbon", kind = "framework")]
unsafe extern "C" {
    static kTISPropertyUnicodeKeyLayoutData: *const c_void;
    fn TISCopyCurrentKeyboardLayoutInputSource() -> *const c_void;
    fn TISGetInputSourceProperty(source: *const c_void, key: *const c_void) -> *const c_void;
    fn CFDataGetBytePtr(data: *const c_void) -> *const u8;
    fn LMGetKbdType() -> u8;
    fn UCKeyTranslate(
        layout: *const u8,
        key: u16,
        action: u16,
        modifiers: u32,
        keyboard: u32,
        options: u32,
        dead_keys: *mut u32,
        room: usize,
        length: *mut usize,
        out: *mut u16,
    ) -> i32;
}

unsafe extern "C" {
    static _dispatch_main_q: c_void;
    fn dispatch_async_f(queue: *const c_void, context: *mut c_void, work: unsafe extern "C" fn(*mut c_void));
    fn pthread_main_np() -> i32;
}

/// How long the main thread may take to say. A paste is not held up for longer than this.
const LAYOUT_WAIT: Duration = Duration::from_millis(200);

/// The V key of the layout in use. The input source functions belong to the main thread, and a paste runs on another.
fn v_key_now() -> u16 {
    unsafe extern "C" fn work(context: *mut c_void) {
        // SAFETY: `context` is the box made below, and this runs once, on the main thread.
        let answer = unsafe { Box::from_raw(context.cast::<SyncSender<u16>>()) };
        // The one who asked may have stopped waiting.
        let _ = answer.send(unsafe { v_key_on_main() });
    }
    // SAFETY: the main queue lives as long as the process, and `work` frees the box.
    unsafe {
        if pthread_main_np() != 0 {
            return v_key_on_main();
        }
        let (answer, key) = sync_channel::<u16>(1);
        dispatch_async_f(&raw const _dispatch_main_q, Box::into_raw(Box::new(answer)).cast(), work);
        key.recv_timeout(LAYOUT_WAIT).unwrap_or_else(|_| {
            log::warn!("the keyboard layout is not known in time; using the US one");
            US_V
        })
    }
}

/// # Safety
/// Only on the main thread.
unsafe fn v_key_on_main() -> u16 {
    const KEY_DOWN: u16 = 0;
    /// Bit 0 is Command: `cmdKey >> 8`.
    const COMMAND: u32 = 1;
    /// `kUCKeyTranslateNoDeadKeysMask`.
    const NO_DEAD_KEYS: u32 = 1;
    // SAFETY: `source` is released once, after the last use of the layout it owns. Null results are handled.
    unsafe {
        let source = TISCopyCurrentKeyboardLayoutInputSource();
        if source.is_null() {
            return US_V;
        }
        let data = TISGetInputSourceProperty(source, kTISPropertyUnicodeKeyLayoutData);
        let layout = if data.is_null() { std::ptr::null() } else { CFDataGetBytePtr(data) };
        let keyboard = u32::from(LMGetKbdType());
        let key = v_key(|key, command| {
            if layout.is_null() {
                return None;
            }
            let (mut dead, mut length, mut out) = (0u32, 0usize, [0u16; 4]);
            let modifiers = if command { COMMAND } else { 0 };
            let status = UCKeyTranslate(
                layout,
                key,
                KEY_DOWN,
                modifiers,
                keyboard,
                NO_DEAD_KEYS,
                &mut dead,
                out.len(),
                &mut length,
                out.as_mut_ptr(),
            );
            (status == 0 && length == 1).then(|| char::from_u32(u32::from(out[0]))).flatten()
        });
        CFRelease(source);
        key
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
