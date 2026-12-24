/// Byte spans of words: alphanumeric runs, joined across `'`, `’` and `-` when both neighbours are alphanumeric.
pub(crate) fn spans(text: &str) -> Vec<(usize, usize)> {
    let mut out = Vec::new();
    let mut start: Option<usize> = None;
    let mut chars = text.char_indices().peekable();
    let mut prev_alnum = false;
    while let Some((i, c)) = chars.next() {
        let joiner =
            matches!(c, '\'' | '’' | '-') && prev_alnum && chars.peek().is_some_and(|&(_, n)| n.is_alphanumeric());
        if c.is_alphanumeric() || joiner {
            if start.is_none() {
                start = Some(i);
            }
            prev_alnum = c.is_alphanumeric();
        } else {
            if let Some(s) = start.take() {
                out.push((s, i));
            }
            prev_alnum = false;
        }
    }
    if let Some(s) = start {
        out.push((s, text.len()));
    }
    out
}

/// Lowercase alphanumeric characters only.
pub(crate) fn letters(text: &str) -> String {
    text.chars().filter(|c| c.is_alphanumeric()).flat_map(char::to_lowercase).collect()
}

/// A coarse sound-alike key: voiced and unvoiced consonants merged, vowels dropped after the first letter.
pub(crate) fn phonetic(letters: &str) -> String {
    let b: Vec<char> = letters.chars().collect();
    let mut out = String::with_capacity(b.len());
    let mut last = '\0';
    let mut i = 0;
    while i < b.len() {
        let c = b[i];
        let next = b.get(i + 1).copied();
        let mut skip = 1;
        let code = match c {
            'a' | 'e' | 'i' | 'o' | 'u' | 'y' => {
                if i == 0 {
                    'a'
                } else {
                    last = '\0';
                    i += 1;
                    continue;
                }
            }
            'h' | 'w' => {
                i += 1;
                continue;
            }
            'p' if next == Some('h') => {
                skip = 2;
                'f'
            }
            'c' if next == Some('k') => {
                skip = 2;
                'k'
            }
            'c' if matches!(next, Some('e' | 'i' | 'y')) => 's',
            'c' | 'q' | 'g' | 'k' => 'k',
            'x' => {
                push_code(&mut out, &mut last, 'k');
                's'
            }
            'z' | 's' => 's',
            'b' | 'p' => 'p',
            'd' | 't' => 't',
            'v' | 'f' => 'f',
            other => other,
        };
        push_code(&mut out, &mut last, code);
        i += skip;
    }
    out
}

fn push_code(out: &mut String, last: &mut char, code: char) {
    if code != *last {
        out.push(code);
    }
    *last = code;
}

/// Levenshtein distance over any comparable sequence.
pub(crate) fn distance<T: PartialEq>(a: &[T], b: &[T]) -> usize {
    if a.is_empty() {
        return b.len();
    }
    let mut row: Vec<usize> = (0..=b.len()).collect();
    for (i, x) in a.iter().enumerate() {
        let mut diag = row[0];
        row[0] = i + 1;
        for (j, y) in b.iter().enumerate() {
            let cur = (diag + usize::from(x != y)).min(row[j] + 1).min(row[j + 1] + 1);
            diag = row[j + 1];
            row[j + 1] = cur;
        }
    }
    row[b.len()]
}

/// Which letters occur: a–z and 0–9 get a bit each, everything else shares the top bit.
pub(crate) fn letter_mask(letters: &[u8]) -> u64 {
    letters.iter().fold(0, |m, &c| {
        m | match c {
            b'a'..=b'z' => 1 << (c - b'a'),
            b'0'..=b'9' => 1 << (26 + c - b'0'),
            _ => 1 << 63,
        }
    })
}

/// Whether the edit distance between `a` and `b` is at most `k`, stopping early once it can't be.
pub(crate) fn within(a: &[u8], b: &[u8], k: usize) -> bool {
    if a.len().abs_diff(b.len()) > k {
        return false;
    }
    let mut stack = [0usize; 64];
    let mut heap = Vec::new();
    let row: &mut [usize] = if b.len() < stack.len() {
        &mut stack[..=b.len()]
    } else {
        heap.resize(b.len() + 1, 0);
        &mut heap
    };
    for (j, slot) in row.iter_mut().enumerate() {
        *slot = j;
    }
    for (i, x) in a.iter().enumerate() {
        let mut diag = row[0];
        row[0] = i + 1;
        let mut best = row[0];
        for (j, y) in b.iter().enumerate() {
            let cur = (diag + usize::from(x != y)).min(row[j] + 1).min(row[j + 1] + 1);
            diag = row[j + 1];
            row[j + 1] = cur;
            best = best.min(cur);
        }
        if best > k {
            return false;
        }
    }
    row[b.len()] <= k
}

/// Edit distance between two strings as a share of the longer one.
pub(crate) fn ratio(a: &str, b: &str) -> f32 {
    let (a, b): (Vec<char>, Vec<char>) = (a.chars().collect(), b.chars().collect());
    let longest = a.len().max(b.len());
    if longest == 0 {
        return 0.0;
    }
    distance(&a, &b) as f32 / longest as f32
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn phonetic_keys_merge_sound_alikes() {
        assert_eq!(phonetic(&letters("cooper net ease")), phonetic("kubernetes"));
        assert_eq!(phonetic("americans"), phonetic("amerikans"));
        assert_ne!(phonetic("monday"), phonetic("tuesday"));
    }

    #[test]
    fn spans_join_apostrophes_and_hyphens() {
        let t = "don't re-use 'it'";
        let w: Vec<&str> = spans(t).into_iter().map(|(s, e)| &t[s..e]).collect();
        assert_eq!(w, ["don't", "re-use", "it"]);
    }

    #[test]
    fn within_matches_distance() {
        assert!(within(b"kitten", b"sitting", 3));
        assert!(!within(b"kitten", b"sitting", 2));
        assert_eq!(distance(b"kitten", b"sitting"), 3);
    }
}
