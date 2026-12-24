use vf_core::PasteChord;

/// The only keys any injector may send. There is no Enter (R17).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Key {
    Insert,
    V,
    Shift,
    Ctrl,
}

/// Held modifiers and the key tapped under them. `CmdV` maps to Ctrl+V off macOS; `Auto` to Shift+Insert.
pub(crate) fn chord_keys(chord: PasteChord) -> (&'static [Key], Key) {
    match chord {
        PasteChord::CtrlV | PasteChord::CmdV => (&[Key::Ctrl], Key::V),
        PasteChord::CtrlShiftV => (&[Key::Ctrl, Key::Shift], Key::V),
        PasteChord::ShiftInsert | PasteChord::Auto => (&[Key::Shift], Key::Insert),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chords_map_to_their_keys() {
        assert_eq!(chord_keys(PasteChord::ShiftInsert), (&[Key::Shift][..], Key::Insert));
        assert_eq!(chord_keys(PasteChord::CtrlV), (&[Key::Ctrl][..], Key::V));
        assert_eq!(chord_keys(PasteChord::CtrlShiftV), (&[Key::Ctrl, Key::Shift][..], Key::V));
        assert_eq!(chord_keys(PasteChord::CmdV), (&[Key::Ctrl][..], Key::V));
        assert_eq!(chord_keys(PasteChord::Auto), chord_keys(PasteChord::ShiftInsert));
    }
}
