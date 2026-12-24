//! How people say file names, and the words around one.

/// A run of letters and digits in the text.
#[derive(Debug, Clone)]
pub struct Word {
    pub start: usize,
    pub end: usize,
    pub lower: String,
}

/// What is between two words.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Gap {
    Space,
    /// "-", "_" or "." with no space after it: the speech model wrote the sign itself.
    Sign(char),
    Slash,
    Stop,
}

pub fn words(text: &str) -> Vec<Word> {
    let mut out = Vec::new();
    let mut start = None;
    for (i, c) in text.char_indices().chain([(text.len(), ' ')]) {
        match (c.is_alphanumeric(), start) {
            (true, None) => start = Some(i),
            (false, Some(s)) => {
                out.push(Word { start: s, end: i, lower: text[s..i].to_lowercase() });
                start = None;
            }
            _ => {}
        }
    }
    out
}

pub fn gap(between: &str) -> Gap {
    match between {
        "/" | " /" | "/ " | " / " => Gap::Slash,
        "." | " ." => Gap::Sign('.'),
        "-" => Gap::Sign('-'),
        "_" => Gap::Sign('_'),
        s if !s.is_empty() && s.chars().all(|c| c == ' ') => Gap::Space,
        _ => Gap::Stop,
    }
}

/// A word that says a sign inside a name.
pub fn sign(word: &str) -> Option<char> {
    match word {
        "dot" => Some('.'),
        "dash" | "hyphen" => Some('-'),
        "underscore" => Some('_'),
        _ => None,
    }
}

/// The name of a letter, as the speech model may spell it.
pub fn letter(word: &str) -> Option<char> {
    let mut chars = word.chars();
    if let (Some(c), None) = (chars.next(), chars.next())
        && c.is_ascii_alphanumeric()
    {
        return Some(c);
    }
    Some(match word {
        "ay" => 'a',
        "bee" => 'b',
        "see" | "sea" | "cee" => 'c',
        "dee" => 'd',
        "ee" => 'e',
        "ef" | "eff" => 'f',
        "gee" => 'g',
        "aitch" => 'h',
        "jay" => 'j',
        "kay" => 'k',
        "el" | "ell" => 'l',
        "em" => 'm',
        "en" => 'n',
        "pee" => 'p',
        "cue" | "queue" => 'q',
        "ar" | "are" => 'r',
        "ess" => 's',
        "tee" | "tea" => 't',
        "you" => 'u',
        "vee" => 'v',
        "ex" => 'x',
        "why" => 'y',
        "zee" | "zed" => 'z',
        _ => return None,
    })
}

/// Endings said as a word, and endings that mean the same.
pub fn ending(word: &str) -> &[&'static str] {
    match word {
        "pie" | "pi" => &["py"],
        "jason" => &["json"],
        "yaml" | "yamel" | "yml" => &["yaml", "yml"],
        "sequel" => &["sql"],
        "markdown" => &["md"],
        "tommel" | "tomml" => &["toml"],
        "jpeg" | "jpg" => &["jpg", "jpeg"],
        _ => &[],
    }
}

/// One spelling for words that sound the same, and digits for numbers.
pub fn sound(word: &str) -> &str {
    match word {
        "zero" => "0",
        "one" => "1",
        "two" | "to" | "too" => "2",
        "three" => "3",
        "four" | "for" => "4",
        "five" => "5",
        "six" => "6",
        "seven" => "7",
        "eight" => "8",
        "nine" => "9",
        "ten" => "10",
        "eleven" => "11",
        "twelve" => "12",
        "sixteen" => "16",
        "eighteen" => "18",
        "sink" => "sync",
        "cash" => "cache",
        "cue" => "queue",
        "right" => "write",
        "root" => "route",
        "roots" => "routes",
        "read" | "red" => "read",
        "bass" => "base",
        "mane" => "main",
        "sequel" => "sql",
        "jason" => "json",
        "pie" => "py",
        "off" => "auth",
        "source" => "src",
        w => w,
    }
}

/// Words that start a name and also an order: "update user dot ts".
pub fn is_order(word: &str) -> bool {
    const ORDERS: &[&str] = &[
        "add", "apply", "build", "bump", "change", "check", "clean", "clear", "copy", "create", "delete", "edit",
        "export", "extend", "fetch", "find", "fix", "format", "generate", "get", "import", "install", "load", "log",
        "make", "merge", "move", "open", "parse", "print", "read", "refactor", "remove", "rename", "replace", "reset",
        "run", "save", "search", "send", "set", "show", "split", "start", "stop", "test", "update", "use",
    ];
    ORDERS.contains(&word)
}

/// Before one of these a word like "update" is an order, not a name.
pub fn before_an_order(word: &str) -> bool {
    [
        "please", "then", "and", "to", "also", "you", "should", "could", "would", "can", "we", "i", "must", "s", "not",
        "t", "now", "just", "or", "will", "first", "next", "so", "but", "instead", "they",
    ]
    .contains(&word)
}

/// After a name these say something about it, so the name was not part of an order.
pub fn says_of_it(word: &str) -> bool {
    const PLAIN: &[&str] =
        &["should", "could", "would", "must", "cannot", "doesn", "isn", "hasn", "shouldn", "still", "never", "already"];
    const NOT: &[&str] = &[
        "this", "always", "across", "perhaps", "besides", "minus", "plus", "unless", "its", "as", "us", "various",
        "yes", "less",
    ];
    PLAIN.contains(&word) || (word.ends_with('s') && !word.ends_with("ss") && !NOT.contains(&word))
}

/// Words that can stand right before a name of one word. After any other word the name may have begun earlier: "user
/// settings dot ts" is not `settings.ts`.
pub fn leads_in(word: &str) -> bool {
    const WORDS: &[&str] = &[
        "a",
        "about",
        "after",
        "against",
        "all",
        "also",
        "an",
        "are",
        "as",
        "at",
        "because",
        "before",
        "behind",
        "below",
        "beside",
        "between",
        "both",
        "but",
        "by",
        "call",
        "called",
        "calls",
        "can",
        "compare",
        "component",
        "crate",
        "did",
        "does",
        "document",
        "either",
        "every",
        "except",
        "explain",
        "file",
        "files",
        "folder",
        "for",
        "from",
        "function",
        "had",
        "has",
        "have",
        "how",
        "if",
        "in",
        "inside",
        "into",
        "is",
        "it",
        "its",
        "keep",
        "leave",
        "like",
        "look",
        "module",
        "my",
        "named",
        "near",
        "neither",
        "nor",
        "of",
        "off",
        "on",
        "only",
        "or",
        "our",
        "out",
        "over",
        "page",
        "paste",
        "per",
        "put",
        "review",
        "rewrite",
        "script",
        "see",
        "shorten",
        "simplify",
        "than",
        "that",
        "the",
        "their",
        "these",
        "this",
        "through",
        "touch",
        "under",
        "until",
        "via",
        "was",
        "were",
        "what",
        "when",
        "where",
        "whether",
        "which",
        "while",
        "why",
        "with",
        "within",
        "without",
        "write",
        "wrong",
        "your",
    ];
    WORDS.contains(&word) || is_order(word) || before_an_order(word)
}

/// Someone who says one of these may mean a name that does not exist yet.
pub fn makes_new(word: &str) -> bool {
    ["create", "creates", "new", "called", "named", "generate", "introduce"].contains(&word)
}

/// "the release notes file": these words before it say that it exists.
pub fn points_at(word: &str) -> bool {
    ["the", "this", "that", "our", "your", "my"].contains(&word)
}

/// What may follow "the release notes file" when the word "file" ends the phrase, unlike in "file size".
pub fn goes_on(word: &str) -> bool {
    const WORDS: &[&str] = &[
        "after", "again", "also", "and", "as", "because", "before", "but", "by", "can", "contains", "could", "did",
        "does", "doesn", "first", "for", "from", "has", "if", "in", "into", "is", "isn", "looks", "must", "needs",
        "now", "of", "on", "or", "please", "says", "should", "so", "still", "than", "that", "then", "to", "too",
        "until", "was", "when", "where", "which", "while", "will", "with", "without", "would", "instead", "here",
        "there", "it", "we",
    ];
    WORDS.contains(&word)
}

/// Written with a dot and not a file: "Node.js".
pub fn is_product(stem: &str, ending: &str) -> bool {
    const JS: &[&str] = &[
        "alpine", "angular", "babylon", "backbone", "chart", "d3", "deno", "discord", "ember", "express", "knockout",
        "moment", "nest", "next", "node", "nuxt", "p5", "react", "socket", "solid", "svelte", "three", "vue", "bun",
    ];
    ending == "js" && JS.contains(&stem)
}
