//! Reading the user's selection for command mode.

use std::time::Duration;

/// Longest wait for the selection owner to answer.
pub const TIMEOUT: Duration = Duration::from_millis(200);
/// Longest selection sent to the model, in chars.
pub const MAX_CHARS: usize = 20_000;

pub(crate) fn read() -> Option<String> {
    #[cfg(target_os = "linux")]
    {
        // The read runs on its own thread so a stuck connection cannot hold the caller past the timeout.
        let (tx, rx) = std::sync::mpsc::sync_channel(1);
        std::thread::Builder::new()
            .name("vf-selection".into())
            .spawn(move || {
                let _ = tx.send(crate::linux::read_primary(TIMEOUT));
            })
            .ok()?;
        let raw = rx.recv_timeout(TIMEOUT + Duration::from_millis(50)).ok().flatten()?;
        clean(&raw)
    }
    #[cfg(not(target_os = "linux"))]
    None
}

/// Trims the selection, drops it when blank, and caps it at [`MAX_CHARS`] chars.
pub fn clean(raw: &str) -> Option<String> {
    let s = raw.trim();
    if s.is_empty() {
        return None;
    }
    let out = match s.char_indices().nth(MAX_CHARS) {
        Some((cut, _)) => s[..cut].trim_end(),
        None => s,
    };
    Some(out.to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn truncates_and_trims() {
        assert_eq!(clean("  hello world \n"), Some("hello world".into()));
        assert_eq!(clean(" \n\t "), None);
        assert_eq!(clean(""), None);
        let long = "é".repeat(MAX_CHARS + 10);
        let out = clean(&long).unwrap();
        assert_eq!(out.chars().count(), MAX_CHARS);
        let exact = "a".repeat(MAX_CHARS);
        assert_eq!(clean(&exact).unwrap(), exact);
    }
}
