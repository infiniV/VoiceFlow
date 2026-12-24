use std::ffi::c_void;
use std::mem::size_of;

use anyhow::bail;
use vf_core::{AppId, InjectMethod, PasteChord, Result};
use windows_sys::Win32::Foundation::{CloseHandle, HANDLE};
use windows_sys::Win32::Security::{GetTokenInformation, TOKEN_ELEVATION, TOKEN_QUERY, TokenElevation};
use windows_sys::Win32::System::Threading::{
    GetCurrentProcess, OpenProcess, OpenProcessToken, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION,
    QueryFullProcessImageNameW,
};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT, KEYEVENTF_EXTENDEDKEY, KEYEVENTF_KEYUP, KEYEVENTF_UNICODE, SendInput,
    VIRTUAL_KEY, VK_CONTROL, VK_INSERT, VK_RETURN, VK_SHIFT,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{GetForegroundWindow, GetWindowThreadProcessId};

use crate::pipeline::{Injector, Typer};

const VK_V: VIRTUAL_KEY = 0x56;

pub(crate) struct SendInputInjector;

fn key(vk: VIRTUAL_KEY, up: bool) -> INPUT {
    let mut flags = if up { KEYEVENTF_KEYUP } else { 0 };
    if vk == VK_INSERT {
        flags |= KEYEVENTF_EXTENDEDKEY;
    }
    INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 { ki: KEYBDINPUT { wVk: vk, wScan: 0, dwFlags: flags, time: 0, dwExtraInfo: 0 } },
    }
}

impl Injector for SendInputInjector {
    fn method(&self) -> InjectMethod {
        InjectMethod::WinSendInput
    }

    fn paste(&self, chord: PasteChord) -> Result<()> {
        let (mods, tap): (&[VIRTUAL_KEY], VIRTUAL_KEY) = match chord {
            PasteChord::ShiftInsert => (&[VK_SHIFT], VK_INSERT),
            PasteChord::CtrlShiftV => (&[VK_CONTROL, VK_SHIFT], VK_V),
            PasteChord::CtrlV | PasteChord::CmdV | PasteChord::Auto => (&[VK_CONTROL], VK_V),
        };
        let mut inputs: Vec<INPUT> = mods.iter().map(|&m| key(m, false)).collect();
        inputs.extend([key(tap, false), key(tap, true)]);
        inputs.extend(mods.iter().rev().map(|&m| key(m, true)));
        // SAFETY: `inputs` is a valid array of INPUT structs of the stated size.
        let sent = unsafe { SendInput(inputs.len() as u32, inputs.as_ptr(), size_of::<INPUT>() as i32) };
        if sent as usize != inputs.len() {
            bail!("SendInput sent {sent} of {} events", inputs.len());
        }
        Ok(())
    }
}

/// Types text with `SendInput` + `KEYEVENTF_UNICODE` (one UTF-16 unit per event); a newline is `VK_RETURN`.
pub(crate) struct SendInputTyper;

fn unicode(unit: u16, up: bool) -> INPUT {
    let flags = KEYEVENTF_UNICODE | if up { KEYEVENTF_KEYUP } else { 0 };
    INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 { ki: KEYBDINPUT { wVk: 0, wScan: unit, dwFlags: flags, time: 0, dwExtraInfo: 0 } },
    }
}

impl Typer for SendInputTyper {
    fn type_text(&self, text: &str) -> Result<InjectMethod> {
        for c in text.chars() {
            let inputs: Vec<INPUT> = if c == '\n' {
                vec![key(VK_RETURN, false), key(VK_RETURN, true)]
            } else if c.is_control() {
                continue;
            } else {
                let mut buf = [0u16; 2];
                let units = c.encode_utf16(&mut buf);
                units.iter().map(|&u| unicode(u, false)).chain(units.iter().map(|&u| unicode(u, true))).collect()
            };
            // SAFETY: `inputs` is a valid array of INPUT structs of the stated size.
            let sent = unsafe { SendInput(inputs.len() as u32, inputs.as_ptr(), size_of::<INPUT>() as i32) };
            if sent as usize != inputs.len() {
                bail!("SendInput sent {sent} of {} events", inputs.len());
            }
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
        Ok(InjectMethod::WinSendInput)
    }
}

struct Handle(HANDLE);

impl Drop for Handle {
    fn drop(&mut self) {
        // SAFETY: the handle came from a successful Open* call and is closed once.
        unsafe { CloseHandle(self.0) };
    }
}

fn token_elevated(process: HANDLE) -> Option<bool> {
    // SAFETY: out-pointers reference live locals of the right size.
    unsafe {
        let mut token: HANDLE = std::ptr::null_mut();
        if OpenProcessToken(process, TOKEN_QUERY, &mut token) == 0 {
            return None;
        }
        let token = Handle(token);
        let mut elevation = TOKEN_ELEVATION { TokenIsElevated: 0 };
        let mut len = 0u32;
        let ok = GetTokenInformation(
            token.0,
            TokenElevation,
            &mut elevation as *mut _ as *mut c_void,
            size_of::<TOKEN_ELEVATION>() as u32,
            &mut len,
        );
        (ok != 0).then_some(elevation.TokenIsElevated != 0)
    }
}

fn foreground_pid() -> Option<u32> {
    // SAFETY: GetForegroundWindow has no preconditions; the pid out-pointer is a live local.
    unsafe {
        let hwnd = GetForegroundWindow();
        if hwnd.is_null() {
            return None;
        }
        let mut pid = 0u32;
        GetWindowThreadProcessId(hwnd, &mut pid);
        (pid != 0).then_some(pid)
    }
}

/// Some(reason) when the foreground window runs elevated and we don't: UIPI drops `SendInput` silently.
pub(crate) fn foreground_blocked() -> Option<String> {
    // SAFETY: GetCurrentProcess returns a pseudo-handle that needs no closing.
    if token_elevated(unsafe { GetCurrentProcess() }) == Some(true) {
        return None;
    }
    let pid = foreground_pid()?;
    // SAFETY: OpenProcess with a pid; a null result is handled.
    let process = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid) };
    if process.is_null() {
        return None;
    }
    let process = Handle(process);
    match token_elevated(process.0) {
        Some(true) | None => Some("the focused window runs as administrator; text copied instead".into()),
        Some(false) => None,
    }
}

pub(crate) fn focused_app() -> Option<AppId> {
    let pid = foreground_pid()?;
    // SAFETY: OpenProcess with a pid; a null result is handled; the buffer outlives the call.
    unsafe {
        let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if process.is_null() {
            return None;
        }
        let process = Handle(process);
        let mut buf = [0u16; 1024];
        let mut len = buf.len() as u32;
        if QueryFullProcessImageNameW(process.0, PROCESS_NAME_WIN32, buf.as_mut_ptr(), &mut len) == 0 {
            return None;
        }
        let path = String::from_utf16_lossy(&buf[..len as usize]);
        let exe = path.rsplit(['\\', '/']).next()?.to_owned();
        Some(AppId(exe))
    }
}
