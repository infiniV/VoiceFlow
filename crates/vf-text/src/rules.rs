/// Sounds that are never a word. "er", "ah", "mm" and "hm" are left out: ER, Ah and mm mean something.
const FILLERS: &[&str] = &["um", "umm", "uh", "uhh", "uhm", "erm", "hmm"];
const STT_PUNCT: &[char] = &[',', '.', ';', ':', '?', '!'];

enum Spoken {
    Mark(&'static str),
    Break(&'static str),
}

const PHRASES: &[(&[&str], Spoken)] = &[
    (&["full", "stop"], Spoken::Mark(".")),
    (&["question", "mark"], Spoken::Mark("?")),
    (&["exclamation", "mark"], Spoken::Mark("!")),
    (&["exclamation", "point"], Spoken::Mark("!")),
    (&["semi", "colon"], Spoken::Mark(";")),
    (&["new", "line"], Spoken::Break("\n")),
    (&["new", "paragraph"], Spoken::Break("\n\n")),
    (&["newline"], Spoken::Break("\n")),
    (&["comma"], Spoken::Mark(",")),
    (&["period"], Spoken::Mark(".")),
    (&["colon"], Spoken::Mark(":")),
    (&["semicolon"], Spoken::Mark(";")),
];

enum Item<'a> {
    Newlines(usize),
    Chunk { lead: &'a str, core: &'a str, trail: &'a str, lower: String },
}

enum Tok {
    Word(String),
    Punct(String),
    Break(String),
}

/// Fillers, spoken punctuation ("comma", "new line"), "scratch that", spacing.
pub fn apply(text: &str, cfg: &vf_core::Text) -> String {
    let items = items(text);
    let mut out: Vec<Tok> = Vec::with_capacity(items.len());
    let mut cap_next = false;
    let mut i = 0;
    while i < items.len() {
        let Item::Chunk { lead, core, trail, lower } = &items[i] else {
            if let Item::Newlines(n) = items[i] {
                out.push(Tok::Break("\n".repeat(n)));
            }
            i += 1;
            continue;
        };

        if cfg.scratch_that && lower == "scratch" && trail.is_empty() && chunk_lower(&items, i + 1) == Some("that") {
            let first = scratch(&mut out);
            let upper = first.as_deref().unwrap_or(core).chars().next().is_some_and(char::is_uppercase);
            cap_next = at_sentence_start(&out) && upper;
            i += 2;
            continue;
        }

        if cfg.spoken_punctuation
            && let Some((len, spoken)) = spoken_at(&items, i)
        {
            let Item::Chunk { trail: last_trail, .. } = &items[i + len - 1] else { unreachable!() };
            match spoken {
                Spoken::Mark(m) => {
                    strip_trailing_punct(&mut out);
                    if !out.is_empty() {
                        out.push(Tok::Punct((*m).to_string()));
                    }
                    cap_next = matches!(*m, "." | "?" | "!");
                }
                Spoken::Break(b) => {
                    out.push(Tok::Break((*b).to_string()));
                    cap_next = true;
                }
            }
            let rest = last_trail.trim_start_matches(STT_PUNCT);
            if !rest.is_empty() && !out.is_empty() {
                out.push(Tok::Punct(rest.to_string()));
            }
            i += len;
            continue;
        }

        // Only a comma can stand loose. A leading dot, colon or "!" belongs to its word: .env, :8080, !important.
        let bare = lead.trim_start_matches(',');
        if !out.is_empty() && bare.len() < lead.len() {
            out.push(Tok::Punct(lead[..lead.len() - bare.len()].to_string()));
        }
        let lead = bare;

        if cfg.fillers && lead.is_empty() && is_filler(&items, i, &out) {
            if at_sentence_start(&out) && core.chars().next().is_some_and(char::is_uppercase) {
                cap_next = true;
            }
            let trails_off = trail.contains("..");
            if let Some(end) = trail.chars().find(|c| !trails_off && matches!(c, '.' | '?' | '!')) {
                strip_trailing_punct(&mut out);
                if !out.is_empty() {
                    out.push(Tok::Punct(end.to_string()));
                }
            }
            i += 1;
            continue;
        }

        if core.is_empty() && lead.is_empty() && trail.is_empty() {
            i += 1;
            continue;
        }
        let mut word = String::with_capacity(lead.len() + core.len() + trail.len());
        word.push_str(lead);
        if cap_next {
            word.push_str(&capitalize(core));
        } else {
            word.push_str(core);
        }
        word.push_str(trail);
        cap_next = false;
        out.push(Tok::Word(word));
        i += 1;
    }
    render(&out)
}

fn items(text: &str) -> Vec<Item<'_>> {
    let mut items = Vec::new();
    let mut rest = text;
    while !rest.is_empty() {
        let ws = rest.len() - rest.trim_start().len();
        if ws > 0 {
            let newlines = rest[..ws].matches('\n').count();
            if newlines > 0 {
                items.push(Item::Newlines(newlines));
            }
            rest = &rest[ws..];
            continue;
        }
        let end = rest.find(char::is_whitespace).unwrap_or(rest.len());
        let chunk = &rest[..end];
        let core_start = chunk.find(char::is_alphanumeric).unwrap_or(chunk.len());
        let core_end = chunk
            .rfind(char::is_alphanumeric)
            .map_or(core_start, |i| i + chunk[i..].chars().next().map_or(0, char::len_utf8));
        let core = &chunk[core_start..core_end];
        items.push(Item::Chunk {
            lead: &chunk[..core_start],
            core,
            trail: &chunk[core_end..],
            lower: core.to_lowercase(),
        });
        rest = &rest[end..];
    }
    items
}

/// All capitals is an acronym (UM, HMM), a number before it makes it a unit ("5 um"), and "uh oh" is a phrase.
fn is_filler(items: &[Item], i: usize, out: &[Tok]) -> bool {
    let Some(Item::Chunk { core, trail, lower, .. }) = items.get(i) else { return false };
    let acronym = core.chars().all(char::is_uppercase);
    let unit = matches!(out.last(), Some(Tok::Word(w)) if w.ends_with(|c: char| c.is_ascii_digit()));
    let phrase = lower == "uh" && trail.is_empty() && matches!(chunk_lower(items, i + 1), Some("oh" | "huh"));
    FILLERS.contains(&lower.as_str())
        && trail.chars().all(|c| c == '…' || STT_PUNCT.contains(&c))
        && !(acronym || unit || phrase)
}

fn chunk_lower<'a>(items: &'a [Item], i: usize) -> Option<&'a str> {
    match items.get(i) {
        Some(Item::Chunk { lower, .. }) => Some(lower),
        _ => None,
    }
}

fn spoken_at(items: &[Item], i: usize) -> Option<(usize, &'static Spoken)> {
    PHRASES.iter().find_map(|(words, spoken)| {
        let matched = words.iter().enumerate().all(|(k, w)| match items.get(i + k) {
            Some(Item::Chunk { lower, trail, lead, .. }) => {
                lower == w && (k + 1 == words.len() || trail.is_empty()) && (k == 0 || lead.is_empty())
            }
            _ => false,
        });
        matched.then_some((words.len(), spoken))
    })
}

fn ends_sentence(w: &str) -> bool {
    w.trim_end_matches(['"', '\'', ')', '’', '”']).ends_with(['.', '?', '!'])
}

fn at_sentence_start(out: &[Tok]) -> bool {
    match out.last() {
        None | Some(Tok::Break(_)) => true,
        Some(Tok::Punct(p)) => ends_sentence(p),
        Some(Tok::Word(w)) => ends_sentence(w),
    }
}

/// Removes the sentence before "scratch that" and returns its first word.
fn scratch(out: &mut Vec<Tok>) -> Option<String> {
    let mut first = None;
    while matches!(out.last(), Some(Tok::Break(_) | Tok::Punct(_))) {
        out.pop();
    }
    if let Some(Tok::Word(w)) = out.last()
        && ends_sentence(w)
        && let Some(Tok::Word(w)) = out.pop()
    {
        first = Some(w);
    }
    while !at_sentence_start(out) {
        if let Some(Tok::Word(w)) = out.pop() {
            first = Some(w);
        }
    }
    first
}

fn strip_trailing_punct(out: &mut Vec<Tok>) {
    while matches!(out.last(), Some(Tok::Punct(p)) if p.chars().all(|c| STT_PUNCT.contains(&c))) {
        out.pop();
    }
    if let Some(Tok::Word(w)) = out.last_mut() {
        let keep = w.trim_end_matches(STT_PUNCT).len();
        if keep > 0 {
            w.truncate(keep);
        }
    }
}

/// Leaves names from code alone: iOS, useState, src/main.rs.
fn capitalize(word: &str) -> String {
    if !word.chars().all(|c| c.is_lowercase() || matches!(c, '\'' | '’' | '-')) {
        return word.to_string();
    }
    let mut chars = word.chars();
    match chars.next() {
        Some(c) => c.to_uppercase().chain(chars).collect(),
        None => String::new(),
    }
}

fn render(out: &[Tok]) -> String {
    let mut s = String::new();
    let mut after_break = true;
    for tok in out {
        match tok {
            Tok::Word(w) => {
                if !after_break {
                    s.push(' ');
                }
                s.push_str(w);
                after_break = false;
            }
            Tok::Punct(p) => {
                s.push_str(p);
                after_break = false;
            }
            Tok::Break(b) => {
                let keep = s.trim_end_matches(' ').len();
                s.truncate(keep);
                s.push_str(b);
                after_break = true;
            }
        }
    }
    s
}
