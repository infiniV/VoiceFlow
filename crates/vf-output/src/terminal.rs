//! What is different about pasting into a terminal: the keys, and how much an agent running in it shows of one paste.

use unicode_segmentation::UnicodeSegmentation;
use vf_core::AppId;

/// Claude Code folds a paste over 800 characters into "[Pasted text #1]", so nobody can read their own prompt
/// (docs/v2/redo/answers/product.md). It counts UTF-16 units, where an emoji is two or more, and so does this.
pub(crate) const PART: usize = 700;

/// The last piece of the app id, in lower case and without `.exe`.
const TERMINALS: [&str; 36] = [
    "alacritty",
    "blackbox",
    "console",
    "contour",
    "cosmicterm",
    "deepin-terminal",
    "foot",
    "footclient",
    "ghostty",
    "gnome-terminal",
    "gnome-terminal-server",
    "guake",
    "iterm2",
    "kgx",
    "kitty",
    "konsole",
    "lxterminal",
    "mate-terminal",
    "ptyxis",
    "qterminal",
    "rio",
    "sakura",
    "st",
    "st-256color",
    "tabby",
    "terminal",
    "terminator",
    "termite",
    "tilda",
    "tilix",
    "warp",
    "warp-stable",
    "wezterm",
    "wezterm-gui",
    "windowsterminal",
    "xfce4-terminal",
];

/// Omarchy opens terminal programs under names of their own.
const PREFIXES: [&str; 2] = ["org.omarchy.", "tui."];

pub(crate) fn is_terminal(app: &AppId) -> bool {
    let id = app.0.to_lowercase();
    let id = id.strip_suffix(".exe").unwrap_or(&id);
    PREFIXES.iter().any(|p| id.starts_with(p)) || TERMINALS.contains(&id.rsplit('.').next().unwrap_or(id))
}

/// `text` in order, cut into pieces of at most [`PART`]: after a space where there is one, and never inside something
/// that shows as one character. The pieces together are `text`, byte for byte, and there is always at least one.
pub(crate) fn parts(text: &str) -> Vec<&str> {
    let units = |s: &str| s.encode_utf16().count();
    let (mut out, mut from, mut space, mut len) = (Vec::new(), 0, 0, 0);
    let whole = text.grapheme_indices(true);
    let pieces = whole.flat_map(|(at, g)| {
        // A letter with hundreds of accents still has to fit.
        let single = if units(g) > PART {
            g.char_indices().map(|(i, c)| (at + i, c.len_utf8())).collect()
        } else {
            vec![(at, g.len())]
        };
        single.into_iter()
    });
    for (at, bytes) in pieces {
        let piece = &text[at..at + bytes];
        while len + units(piece) > PART {
            let cut = if space > from { space } else { at };
            out.push(&text[from..cut]);
            (from, len) = (cut, units(&text[cut..at]));
        }
        len += units(piece);
        if piece.chars().all(char::is_whitespace) {
            space = at + bytes;
        }
    }
    out.push(&text[from..]);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn knows_a_terminal_by_its_id_on_every_system() {
        for id in [
            "foot",
            "Alacritty",
            "com.mitchellh.ghostty",
            "org.gnome.Terminal",
            "org.kde.konsole",
            "WindowsTerminal.exe",
            "com.googlecode.iterm2",
            "org.omarchy.agent",
            "TUI.float",
        ] {
            assert!(is_terminal(&AppId(id.into())), "{id}");
        }
        for id in ["firefox", "code", "Code.exe", "org.gnome.TextEditor", "slack", "footer", ""] {
            assert!(!is_terminal(&AppId(id.into())), "{id}");
        }
    }

    #[track_caller]
    fn check(text: &str) -> Vec<&str> {
        let p = parts(text);
        assert_eq!(p.concat(), text);
        assert!(
            p.iter().all(|p| p.encode_utf16().count() <= PART),
            "{:?}",
            p.iter().map(|p| p.len()).collect::<Vec<_>>()
        );
        p
    }

    #[test]
    fn cuts_after_a_space_and_keeps_every_byte() {
        assert_eq!(check("short"), ["short"]);
        assert_eq!(check(""), [""]);
        assert_eq!(check(&"x".repeat(700)).len(), 1);
        let long = "Déjà vu 👩‍👩‍👧 naïve, e\u{301}t\u{301}e. 東京 ".repeat(60);
        let p = check(&long);
        assert!(p.len() >= 3 && p[..p.len() - 1].iter().all(|p| p.ends_with(' ')));
    }

    #[test]
    fn without_a_space_it_cuts_between_what_shows_as_characters() {
        for one in ["👩‍👩‍👧", "🇵🇰", "e\u{301}", "東"] {
            for p in check(&one.repeat(900)) {
                assert!(p.starts_with(one) && p.ends_with(one) && p.len() % one.len() == 0, "cut inside {one}");
            }
        }
        check(&format!("a{}", "\u{301}".repeat(2000)));
    }

    #[test]
    fn a_word_longer_than_a_part_after_a_space() {
        assert_eq!(check(&format!("hi {}", "x".repeat(1500))).len(), 4);
    }
}
