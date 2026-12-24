//! Pure text helpers: reasoning stripping, the cleanup validator and transcript chunking.

use std::collections::HashSet;

/// Largest relative change in word count the validator accepts.
pub const MAX_WORD_DELTA: f64 = 0.40;

/// Removes `<think>…</think>` blocks that local reasoning models (Qwen, DeepSeek on Ollama) put in `content`.
pub fn strip_reasoning(s: &str) -> String {
    let mut out = s;
    let mut owned = String::new();
    if let Some(end) = out.find("</think>")
        && !out[..end].contains("<think>")
    {
        out = &out[end + "</think>".len()..];
    }
    while let Some(start) = out.find("<think>") {
        owned.push_str(&out[..start]);
        match out[start..].find("</think>") {
            Some(end) => out = &out[start + end + "</think>".len()..],
            None => {
                out = "";
                break;
            }
        }
    }
    owned.push_str(out);
    owned.trim().to_owned()
}

/// Whitespace-separated words that contain at least one letter or digit.
pub fn word_count(s: &str) -> usize {
    s.split_whitespace().filter(|w| w.chars().any(char::is_alphanumeric)).count()
}

fn tokens(s: &str) -> Vec<String> {
    s.split(|c: char| !(c.is_alphanumeric() || c == '\'' || c == '\u{2019}'))
        .map(|t| t.chars().filter(|c| c.is_alphanumeric()).flat_map(char::to_lowercase).collect::<String>())
        .filter(|t| !t.is_empty())
        .collect()
}

/// Words a cleanup may add without adding content: articles, pronouns, auxiliaries, prepositions, conjunctions,
/// positive contractions (apostrophes stripped) and the standard forms of informal speech ("gonna" → "going").
const FUNCTION_WORDS: &[&str] = &[
    "a", "an", "the", "i", "me", "my", "mine", "we", "us", "our", "ours", "you", "your", "yours", "he", "him", "his",
    "she", "her", "hers", "it", "its", "they", "them", "their", "theirs", "this", "that", "these", "those", "who",
    "whom", "whose", "which", "what", "am", "is", "are", "was", "were", "be", "been", "being", "do", "does", "did",
    "have", "has", "had", "will", "would", "shall", "should", "can", "could", "may", "might", "must", "to", "of", "in",
    "on", "at", "by", "for", "with", "from", "into", "onto", "about", "as", "than", "then", "so", "and", "or", "but",
    "if", "because", "also", "just", "there", "here", "up", "out", "all", "im", "ive", "id", "ill", "youre", "youve",
    "youd", "youll", "hes", "shes", "itll", "thats", "theres", "whats", "lets", "were", "weve", "wed", "well",
    "theyre", "theyve", "theyd", "theyll", "going", "want", "got", "kind", "sort", "let", "give", "okay", "ok", "yes",
    "yeah", "please", "s", "t", "re", "ll", "ve", "d", "m",
];

/// Negative contractions are content (they add a negation) unless the input already negates.
const NEGATIONS: &[&str] = &[
    "not", "no", "never", "dont", "doesnt", "didnt", "cant", "cannot", "wont", "wouldnt", "shouldnt", "couldnt",
    "isnt", "arent", "wasnt", "werent", "havent", "hasnt", "hadnt", "mustnt", "neednt", "aint",
];

const NUMBER_WORDS: &[&str] = &[
    "zero",
    "oh",
    "one",
    "two",
    "three",
    "four",
    "five",
    "six",
    "seven",
    "eight",
    "nine",
    "ten",
    "eleven",
    "twelve",
    "thirteen",
    "fourteen",
    "fifteen",
    "sixteen",
    "seventeen",
    "eighteen",
    "nineteen",
    "twenty",
    "thirty",
    "forty",
    "fifty",
    "sixty",
    "seventy",
    "eighty",
    "ninety",
    "hundred",
    "thousand",
    "million",
    "billion",
    "first",
    "second",
    "third",
    "fourth",
    "fifth",
    "sixth",
    "seventh",
    "eighth",
    "ninth",
    "tenth",
    "half",
    "quarter",
    "dozen",
    "percent",
    "dollars",
    "dollar",
    "cents",
    "euros",
    "pounds",
    "oclock",
    "am",
    "pm",
    "point",
];

fn edit_distance(a: &[char], b: &[char]) -> usize {
    let mut prev: Vec<usize> = (0..=b.len()).collect();
    let mut cur = vec![0; b.len() + 1];
    for (i, ca) in a.iter().enumerate() {
        cur[0] = i + 1;
        for (j, cb) in b.iter().enumerate() {
            cur[j + 1] = (prev[j] + usize::from(ca != cb)).min(prev[j + 1] + 1).min(cur[j] + 1);
        }
        std::mem::swap(&mut prev, &mut cur);
    }
    prev[b.len()]
}

/// Same word up to a typo, an inflection or a fixed transcription error: about one edit per five letters.
fn similar(a: &str, b: &str) -> bool {
    if a == b {
        return true;
    }
    let (ca, cb): (Vec<char>, Vec<char>) = (a.chars().collect(), b.chars().collect());
    let (short, long) = (ca.len().min(cb.len()), ca.len().max(cb.len()));
    if short >= 4 && (a.starts_with(b) || b.starts_with(a)) {
        return true;
    }
    if long < 4 {
        return false;
    }
    edit_distance(&ca, &cb) <= 1 + (long - 4) / 5
}

/// Words in `output` that neither appear in `input` (up to [`similar`], or as two or three joined input words) nor
/// belong to the function-word, number or vocabulary sets.
pub fn novel_words(input: &str, output: &str, vocabulary: &[String]) -> Vec<String> {
    let seq = tokens(input);
    let set: HashSet<&str> = seq.iter().map(String::as_str).collect();
    let vocab: HashSet<String> = vocabulary.iter().flat_map(|v| tokens(v)).collect();
    let has_numbers = seq.iter().any(|t| t.chars().any(|c| c.is_ascii_digit()) || NUMBER_WORDS.contains(&t.as_str()));
    let negates = seq.iter().any(|t| NEGATIONS.contains(&t.as_str()));
    let joined: Vec<String> = (2..=3).flat_map(|n| seq.windows(n).map(|w| w.concat())).collect();

    let mut novel = Vec::new();
    let mut seen = HashSet::new();
    for t in tokens(output) {
        if !seen.insert(t.clone()) {
            continue;
        }
        let ok = set.contains(t.as_str())
            || vocab.contains(&t)
            || FUNCTION_WORDS.contains(&t.as_str())
            || (negates && NEGATIONS.contains(&t.as_str()))
            || (has_numbers && (t.chars().any(|c| c.is_ascii_digit()) || NUMBER_WORDS.contains(&t.as_str())))
            || seq.iter().any(|s| similar(&t, s))
            || joined.iter().any(|j| similar(&t, j));
        if !ok {
            novel.push(t);
        }
    }
    novel
}

/// [`crate::validate_cleanup`] with dictionary terms the output may introduce.
///
/// Rejects empty output, a word count that moved by more than [`MAX_WORD_DELTA`], and output with more than one
/// novel word (see [`novel_words`]) per eight words. Short outputs (under eight words) may add none.
pub fn validate_cleanup_with(input: &str, output: &str, vocabulary: &[String]) -> Result<(), String> {
    let output = output.trim();
    if output.is_empty() {
        return Err("empty output".into());
    }
    let (wi, wo) = (word_count(input), word_count(output));
    if wi == 0 {
        return if wo == 0 { Ok(()) } else { Err("output for an empty input".into()) };
    }
    let delta = (wo as f64 - wi as f64).abs() / wi as f64;
    if delta > MAX_WORD_DELTA {
        return Err(format!("word count changed by {:.0}% ({wi} -> {wo} words)", delta * 100.0));
    }
    let novel = novel_words(input, output, vocabulary);
    let allowed = tokens(output).len() / 8;
    if novel.len() > allowed {
        return Err(format!("adds words not in the input: {}", novel.join(", ")));
    }
    Ok(())
}

/// Rough token count (4 characters per token), enough to size chunks with margin.
pub fn estimate_tokens(s: &str) -> usize {
    s.chars().count().div_ceil(4)
}

/// Splits `text` into chunks of at most `max_tokens` estimated tokens, cutting at line breaks, then sentence ends,
/// then spaces, and only inside a word when one word alone is too long.
pub fn chunk_text(text: &str, max_tokens: usize) -> Vec<String> {
    let max_chars = max_tokens.max(1) * 4;
    let mut units = Vec::new();
    split_units(text, max_chars, 0, &mut units);
    let mut chunks = Vec::new();
    let mut cur = String::new();
    let mut cur_len = 0;
    for u in units {
        let len = u.chars().count();
        if cur_len + len > max_chars && !cur.is_empty() {
            chunks.push(std::mem::take(&mut cur));
            cur_len = 0;
        }
        cur.push_str(u);
        cur_len += len;
    }
    chunks.push(cur);
    chunks.into_iter().map(|c| c.trim().to_owned()).filter(|c| !c.is_empty()).collect()
}

fn split_units<'a>(s: &'a str, max_chars: usize, level: usize, out: &mut Vec<&'a str>) {
    if s.chars().count() <= max_chars {
        out.push(s);
        return;
    }
    let pieces: Vec<&str> = match level {
        0 => s.split_inclusive('\n').collect(),
        1 => split_sentences(s),
        2 => s.split_inclusive(' ').collect(),
        _ => {
            let mut rest = s;
            while !rest.is_empty() {
                let cut = rest.char_indices().nth(max_chars).map_or(rest.len(), |(i, _)| i);
                out.push(&rest[..cut]);
                rest = &rest[cut..];
            }
            return;
        }
    };
    for p in pieces {
        split_units(p, max_chars, level + 1, out);
    }
}

fn split_sentences(s: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let mut start = 0;
    let mut prev_end = false;
    for (i, c) in s.char_indices() {
        if prev_end && c == ' ' {
            out.push(&s[start..i + 1]);
            start = i + 1;
        }
        prev_end = matches!(c, '.' | '?' | '!');
    }
    if start < s.len() {
        out.push(&s[start..]);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strips_reasoning_blocks() {
        assert_eq!(strip_reasoning("<think>hmm\nok</think>\n\nHello there."), "Hello there.");
        assert_eq!(strip_reasoning("lost opening</think> Done."), "Done.");
        assert_eq!(strip_reasoning("A <think>x</think>B"), "A B");
        assert_eq!(strip_reasoning("plain"), "plain");
        assert_eq!(strip_reasoning("<think>never closed"), "");
    }

    #[test]
    fn word_count_ignores_punctuation_only_tokens() {
        assert_eq!(word_count("Hello , world - again."), 3);
        assert_eq!(word_count("   "), 0);
    }

    #[test]
    fn similar_words() {
        assert!(similar("kubernetes", "kubernetis"));
        assert!(similar("meeting", "meetings"));
        assert!(similar("send", "sent"));
        assert!(!similar("cat", "car"));
        assert!(!similar("tuesday", "thursday"));
    }

    #[test]
    fn chunk_text_respects_budget_and_keeps_all_text() {
        let line = "Speaker one said something about the roadmap. Then another thing was decided.\n";
        let text = line.repeat(500);
        let chunks = chunk_text(&text, 1000);
        assert!(chunks.len() > 1);
        for c in &chunks {
            assert!(estimate_tokens(c) <= 1000, "chunk of {} tokens", estimate_tokens(c));
        }
        let joined: String = chunks.join(" ");
        assert_eq!(word_count(&joined), word_count(&text));
    }

    #[test]
    fn chunk_text_splits_one_long_line_at_sentences() {
        let text = "This is a sentence that goes on. ".repeat(200);
        let chunks = chunk_text(&text, 100);
        assert!(chunks.len() > 1);
        assert!(chunks.iter().all(|c| c.ends_with('.')));
        assert!(chunks.iter().all(|c| c.chars().count() <= 400));
    }

    #[test]
    fn chunk_text_hard_splits_a_giant_word() {
        let text = "x".repeat(1000);
        let chunks = chunk_text(&text, 50);
        assert_eq!(chunks.len(), 5);
        assert_eq!(chunks.concat(), text);
    }

    #[test]
    fn chunk_text_short_text_is_one_chunk() {
        assert_eq!(chunk_text("  hello world \n", 12_000), vec!["hello world".to_owned()]);
        assert!(chunk_text("", 12_000).is_empty());
    }
}
