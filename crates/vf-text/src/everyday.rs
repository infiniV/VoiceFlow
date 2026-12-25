//! 69,211 everyday English words, so learning can leave them alone. Source and licence: `words/LICENSE.txt`.
use std::sync::OnceLock;

const WORDS: &str = include_str!("../words/everyday.txt");

fn list() -> &'static [&'static str] {
    static LIST: OnceLock<Vec<&str>> = OnceLock::new();
    LIST.get_or_init(|| WORDS.lines().collect())
}

/// Whether `word` is an everyday word, a number, or several of those joined by hyphens. "five-minute" and "company's"
/// are; "GitHub", "created_at" and "main.rs" are not.
pub fn everyday(word: &str) -> bool {
    let known = |w: &str| list().binary_search(&w).is_ok();
    let word = word.replace('\u{2019}', "'").to_lowercase();
    word.trim_matches(|c: char| !c.is_alphanumeric())
        .split('-')
        .all(|part| !part.contains(char::is_alphabetic) || known(part) || part.strip_suffix("'s").is_some_and(known))
}

/// A fix is worth asking about only when it brings in a word that is not everyday, and when what was heard is more than
/// one everyday word. "cooper net ease" may become "Kubernetes"; "all" must stay "all".
pub(crate) fn worth_learning(heard: &str, fixed: &str) -> bool {
    let one_everyday_word = heard.split_whitespace().count() == 1 && everyday(heard);
    !one_everyday_word && fixed.split_whitespace().any(|w| !everyday(w))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_list_is_sorted_and_whole() {
        assert_eq!(list().len(), 69_211);
        assert!(list().is_sorted(), "binary search needs byte order; rebuild it with words/build.py");
    }

    #[test]
    fn everyday_words_in_any_form() {
        for w in
            ["old", "Already", "don\u{2019}t", "company's", "five-minute", "42", "3:15", "Monday", "colour", "and,"]
        {
            assert!(everyday(w), "{w}");
        }
        for w in ["Kubernetes", "GitHub", "tokio", "created_at", "main.rs", "useState", "kubectl", "Jonn", "ext4821"] {
            assert!(!everyday(w), "{w}");
        }
    }
}
