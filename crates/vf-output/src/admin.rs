//! Windows lets a program send keys only to programs that run at its own level or below, and SendInput does not say when
//! it was refused for that. So the window in front is asked first.

/// What could be found out about the program that owns the window in front.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Owner {
    /// No window, or its program just ended.
    Gone,
    /// Windows doesn't let us look at it.
    Closed,
    /// Whether it runs as administrator.
    Known(bool),
}

/// Why a paste would not arrive, if so. In doubt the text stays on the clipboard: a paste nobody gets is lost.
pub(crate) fn blocked(we_are_admin: bool, owner: Owner) -> Option<&'static str> {
    match owner {
        _ if we_are_admin => None,
        Owner::Gone | Owner::Known(false) => None,
        Owner::Known(true) => {
            Some("That window runs as administrator, and Windows keeps other apps from typing there.")
        }
        Owner::Closed => Some("Windows keeps other apps from typing into that window."),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_administrator_window_is_named_and_an_unknown_one_is_not_called_that() {
        assert!(blocked(false, Owner::Known(true)).unwrap().contains("administrator"));
        assert!(!blocked(false, Owner::Closed).unwrap().contains("administrator"));
    }

    #[test]
    fn everything_else_gets_the_paste() {
        assert_eq!(blocked(false, Owner::Known(false)), None);
        assert_eq!(blocked(false, Owner::Gone), None);
        for owner in [Owner::Gone, Owner::Closed, Owner::Known(true), Owner::Known(false)] {
            assert_eq!(blocked(true, owner), None, "{owner:?}");
        }
    }
}
