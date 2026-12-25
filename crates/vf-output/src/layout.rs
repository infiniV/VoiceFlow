//! Which key types a V. macOS names keys by their place, and on Dvorak another key is in V's place on a US keyboard.

/// The key in V's place on a US keyboard, `kVK_ANSI_V`.
pub(crate) const US_V: u16 = 0x09;
/// Key numbers are below this.
const KEYS: u16 = 128;

/// The key that gives "v" while Command is held, which is what an app compares with Cmd+V: "Dvorak - QWERTY" and most
/// layouts without Latin letters change to QWERTY for that. Else the key that gives "v" alone, else the US one.
/// `types(key, command)` is what the layout gives.
pub(crate) fn v_key(types: impl Fn(u16, bool) -> Option<char>) -> u16 {
    let gives = |command| (0..KEYS).find(|k| types(*k, command).is_some_and(|c| c.eq_ignore_ascii_case(&'v')));
    gives(true).or_else(|| gives(false)).unwrap_or(US_V)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Where Dvorak has its V: on the key that is a period on a US keyboard.
    const DVORAK_V: u16 = 0x2F;

    fn us(key: u16) -> Option<char> {
        (key == US_V).then_some('v')
    }

    fn dvorak(key: u16) -> Option<char> {
        match key {
            US_V => Some('k'),
            DVORAK_V => Some('v'),
            _ => None,
        }
    }

    #[test]
    fn v_is_found_by_what_it_types() {
        assert_eq!(v_key(|k, _| us(k)), US_V);
        assert_eq!(v_key(|k, _| dvorak(k)), DVORAK_V);
    }

    #[test]
    fn command_decides_where_it_changes_the_layout() {
        assert_eq!(v_key(|k, command| if command { us(k) } else { dvorak(k) }), US_V, "Dvorak - QWERTY");
        let russian = |k, command| if command { us(k) } else { (k == US_V).then_some('м') };
        assert_eq!(v_key(russian), US_V);
    }

    #[test]
    fn a_layout_without_v_falls_back() {
        assert_eq!(v_key(|k, command| if command { None } else { dvorak(k) }), DVORAK_V);
        assert_eq!(v_key(|_, _| None), US_V);
    }
}
