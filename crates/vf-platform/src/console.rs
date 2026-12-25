//! A release build on Windows is a window program, which starts without a console. `voiceflow doctor` typed into a
//! terminal would print nothing.

/// Whether this command line prints for a person. The app itself stays quiet, and the speech worker talks over pipes.
fn prints(args: &[String]) -> bool {
    args.first().is_some_and(|a| a != "stt-worker")
}

/// Borrows the terminal the command was typed into. Output that goes to a file or a pipe keeps going there. Call it
/// before anything is printed.
pub fn attach(args: &[String]) {
    if prints(args) {
        #[cfg(target_os = "windows")]
        attach_to_parent();
    }
}

#[cfg(target_os = "windows")]
fn attach_to_parent() {
    use windows_sys::Win32::Foundation::INVALID_HANDLE_VALUE;
    use windows_sys::Win32::System::Console::{
        ATTACH_PARENT_PROCESS, AttachConsole, GetStdHandle, STD_ERROR_HANDLE, STD_OUTPUT_HANDLE, SetStdHandle,
    };
    // SAFETY: plain calls on this process's own standard handles. Without a parent console AttachConsole fails and
    // changes nothing. std asks for the handle on every write, so it finds the new one.
    unsafe {
        let given = [STD_OUTPUT_HANDLE, STD_ERROR_HANDLE].map(|which| (which, GetStdHandle(which)));
        if AttachConsole(ATTACH_PARENT_PROCESS) == 0 {
            return;
        }
        for (which, handle) in given {
            if !handle.is_null() && handle != INVALID_HANDLE_VALUE {
                SetStdHandle(which, handle);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_commands_a_person_types_use_the_terminal() {
        let args = |s: &str| s.split_whitespace().map(String::from).collect::<Vec<_>>();
        for typed in ["doctor", "transcribe talk.wav", "ptt start", "nonsense"] {
            assert!(prints(&args(typed)), "{typed}");
        }
        for quiet in ["", "stt-worker"] {
            assert!(!prints(&args(quiet)), "{quiet:?}");
        }
    }
}
