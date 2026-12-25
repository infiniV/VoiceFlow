use std::ffi::c_void;
use std::mem::size_of;

use anyhow::bail;
use vf_core::{AppId, InjectMethod, PasteChord, Result};
use windows_sys::Win32::Foundation::{CloseHandle, ERROR_ACCESS_DENIED, GetLastError, HANDLE};
use windows_sys::Win32::Security::{GetTokenInformation, TOKEN_ELEVATION, TOKEN_QUERY, TokenElevation};
use windows_sys::Win32::System::Threading::{
    GetCurrentProcess, OpenProcess, OpenProcessToken, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION,
    QueryFullProcessImageNameW,
};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT, KEYEVENTF_EXTENDEDKEY, KEYEVENTF_KEYUP, SendInput, VIRTUAL_KEY,
    VK_CONTROL, VK_INSERT, VK_SHIFT,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{GetForegroundWindow, GetWindowThreadProcessId};

use crate::Window;
use crate::admin::{Owner, blocked};
use crate::pipeline::{Desktop, Injector};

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

pub(crate) struct Win;

impl Desktop for Win {
    fn focused(&self) -> Option<Window> {
        // SAFETY: GetForegroundWindow has no preconditions.
        let hwnd = unsafe { GetForegroundWindow() } as usize;
        (hwnd != 0).then(|| Window { id: hwnd.to_string(), app: focused_app(), pid: foreground_pid() })
    }

    fn blocked(&self) -> Option<String> {
        // SAFETY: GetCurrentProcess returns a pseudo-handle that needs no closing.
        let we_are_admin = token_elevated(unsafe { GetCurrentProcess() }) == Some(true);
        blocked(we_are_admin, owner()).map(Into::into)
    }
}

fn owner() -> Owner {
    let Some(pid) = foreground_pid() else { return Owner::Gone };
    // SAFETY: OpenProcess with a pid; a null result is handled, and GetLastError is read right after it.
    unsafe {
        let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if process.is_null() {
            return if GetLastError() == ERROR_ACCESS_DENIED { Owner::Closed } else { Owner::Gone };
        }
        let process = Handle(process);
        token_elevated(process.0).map_or(Owner::Closed, Owner::Known)
    }
}

fn focused_app() -> Option<AppId> {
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
