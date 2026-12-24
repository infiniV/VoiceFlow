use std::process::Command;

use anyhow::{Context, bail};
use vf_core::{InjectMethod, PasteChord, Result};

use super::keys::{Key, chord_keys};
use crate::pipeline::Injector;

/// The `wtype` binary, last resort on virtual-keyboard compositors.
pub(crate) struct Wtype;

impl Wtype {
    pub fn available() -> bool {
        std::env::var_os("PATH").is_some_and(|path| std::env::split_paths(&path).any(|dir| dir.join("wtype").is_file()))
    }
}

pub(crate) fn wtype_args(chord: PasteChord) -> Vec<&'static str> {
    let (mods, key) = chord_keys(chord);
    let name = |k: &Key| match k {
        Key::Shift => "shift",
        Key::Ctrl => "ctrl",
        Key::Insert => "Insert",
        Key::V => "v",
    };
    let mut args = Vec::new();
    for m in mods {
        args.extend(["-M", name(m)]);
    }
    args.extend(["-k", name(&key)]);
    for m in mods.iter().rev() {
        args.extend(["-m", name(m)]);
    }
    args
}

impl Injector for Wtype {
    fn method(&self) -> InjectMethod {
        InjectMethod::WtypeBin
    }

    fn paste(&self, chord: PasteChord) -> Result<()> {
        let out = Command::new("wtype").args(wtype_args(chord)).output().context("could not run wtype")?;
        if !out.status.success() {
            bail!("wtype failed: {}", String::from_utf8_lossy(&out.stderr).trim());
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wtype_args_press_and_release_modifiers() {
        assert_eq!(wtype_args(PasteChord::ShiftInsert), ["-M", "shift", "-k", "Insert", "-m", "shift"]);
        assert_eq!(
            wtype_args(PasteChord::CtrlShiftV),
            ["-M", "ctrl", "-M", "shift", "-k", "v", "-m", "shift", "-m", "ctrl"]
        );
        assert!(!wtype_args(PasteChord::CtrlV).iter().any(|a| a.eq_ignore_ascii_case("return")));
    }
}
