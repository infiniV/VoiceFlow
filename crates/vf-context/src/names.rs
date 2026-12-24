//! Puts the file names of one project into a text.
//!
//! A name is written only where the speaker said that a file was meant: its ending ("dot ts"), or the word "file" after
//! two words or more ("the release notes file"). Then exactly one name may fit. The same name in several folders is one
//! name: it is written without a folder unless the speaker said the folder, and then with what they said. Anything else
//! stays as it is.

use crate::said::{self, Gap, Word};
use std::collections::{HashMap, HashSet};
use std::ops::Range;

/// A spoken name has at most this many words.
const LONGEST: usize = 10;
/// Letters a misheard name must have, for one wrong letter and for two.
const ONE_WRONG: usize = 7;
const TWO_WRONG: usize = 12;
/// Comparisons of misheard names per text. Past it such names are left as they are.
const MOST_COMPARED: usize = 20_000;

type Index = HashMap<Box<str>, Vec<u32>>;

struct Name {
    path: Box<str>,
    /// Where the file name begins in `path`.
    base: u32,
    /// Letters and digits of the name without its ending, in lower case.
    letters: Box<str>,
    /// In lower case; empty for a name like `Dockerfile`.
    ending: Box<str>,
}

impl Name {
    fn file(&self) -> &str {
        &self.path[self.base as usize..]
    }
}

pub struct Names {
    all: Vec<Name>,
    /// By letters and ending: `settingsfields.ts`.
    exact: Index,
    /// By [`said::sound`] and ending, where that differs from `exact`.
    sound: Index,
    /// By letters alone.
    letters: Index,
    /// Folder names by their letters.
    folders: HashMap<Box<str>, Vec<Box<str>>>,
    /// By ending and the first four letters, and by ending and the last four: one wrong letter leaves one of them.
    ends: Index,
    endings: HashSet<Box<str>>,
}

/// A change to the text.
struct Fix {
    at: Range<usize>,
    write: String,
}

/// The words of one spoken name, without the signs.
struct Stem {
    letters: String,
    sound: String,
    count: usize,
    /// Signs the speaker or the speech model put in, after so many letters.
    signs: Vec<(usize, char)>,
}

impl Names {
    /// `files` are paths relative to the project, with `/`.
    pub fn new(files: Vec<String>) -> Names {
        let mut n = Names {
            all: Vec::with_capacity(files.len()),
            exact: HashMap::new(),
            sound: HashMap::new(),
            letters: HashMap::new(),
            folders: HashMap::new(),
            ends: HashMap::new(),
            endings: HashSet::new(),
        };
        let mut seen: HashSet<&str> = HashSet::new();
        for path in &files {
            let base = path.rfind('/').map_or(0, |i| i + 1);
            let file = &path[base..];
            let (stem, ending) = match file.rsplit_once('.') {
                Some((s, e)) if !s.is_empty() && e.contains(char::is_alphabetic) => (s, e.to_lowercase()),
                _ => (file, String::new()),
            };
            let letters = letters(stem);
            let id = n.all.len() as u32;
            for part in path[..base].split('/').filter(|p| !p.is_empty() && seen.insert(p)) {
                n.folders.entry(self::letters(part).into()).or_default().push(part.into());
            }
            if !letters.is_empty() {
                add(&mut n.exact, format!("{letters}.{ending}"), id);
                let sound = sound_of(parts(stem).iter().map(String::as_str));
                if sound != letters {
                    add(&mut n.sound, format!("{sound}.{ending}"), id);
                }
                for key in ends(&letters, &ending) {
                    add(&mut n.ends, key, id);
                }
                add(&mut n.letters, letters.clone(), id);
                if !ending.is_empty() {
                    n.endings.insert(ending.as_str().into());
                }
            }
            n.all.push(Name {
                path: path.as_str().into(),
                base: base as u32,
                letters: letters.into(),
                ending: ending.into(),
            });
        }
        n
    }

    pub fn len(&self) -> usize {
        self.all.len()
    }

    pub fn is_empty(&self) -> bool {
        self.all.is_empty()
    }

    /// Whether these are the names of exactly `files`.
    pub fn is_from(&self, files: &[String]) -> bool {
        self.all.len() == files.len() && self.all.iter().zip(files).all(|(n, f)| *n.path == **f)
    }

    /// `text` with the names it means, and how many were written. `keep` is what the user's own words and snippets
    /// wrote: a name never replaces one of them.
    pub fn apply(&self, text: &str, keep: &[&str]) -> (String, usize) {
        let words = said::words(text);
        let gaps = words.windows(2).map(|w| said::gap(&text[w[0].end..w[1].start])).collect();
        let mut look = Look { names: self, text, words, gaps, keep: kept(text, keep), left: MOST_COMPARED };
        let fixes = look.all();
        let mut out = String::with_capacity(text.len());
        let mut last = 0;
        for f in &fixes {
            out.push_str(&text[last..f.at.start]);
            out.push_str(&f.write);
            last = f.at.end;
        }
        out.push_str(&text[last..]);
        (out, fixes.len())
    }

    fn get<'a>(&'a self, index: &'a Index, key: &str) -> &'a [u32] {
        index.get(key).map_or(&[], Vec::as_slice)
    }

    /// The file name all of `ids` share.
    fn one_file(&self, ids: &[u32]) -> Option<&str> {
        let first = self.all[*ids.first()? as usize].file();
        ids.iter().all(|i| self.all[*i as usize].file() == first).then_some(first)
    }
}

fn add(index: &mut Index, key: String, id: u32) {
    index.entry(key.into()).or_default().push(id);
}

fn letters(s: &str) -> String {
    s.chars().filter(|c| c.is_alphanumeric()).flat_map(char::to_lowercase).collect()
}

fn sound_of<'a>(words: impl Iterator<Item = &'a str>) -> String {
    words.map(said::sound).collect()
}

/// `parseTideCSV2` is parse, tide, csv, 2.
fn parts(name: &str) -> Vec<String> {
    let chars: Vec<char> = name.chars().collect();
    let mut out: Vec<String> = Vec::new();
    let mut fresh = true;
    for (i, &c) in chars.iter().enumerate() {
        if !c.is_alphanumeric() {
            fresh = true;
            continue;
        }
        if i > 0 && !fresh {
            let (before, next) = (chars[i - 1], chars.get(i + 1));
            let hump = c.is_uppercase() && (before.is_lowercase() || next.is_some_and(|n| n.is_lowercase()));
            fresh = hump || before.is_numeric() != c.is_numeric();
        }
        if fresh {
            out.push(String::new());
            fresh = false;
        }
        if let Some(word) = out.last_mut() {
            word.extend(c.to_lowercase());
        }
    }
    out
}

/// The keys of `ends` for a name long enough to be told by most of its letters.
fn ends(letters: &str, ending: &str) -> Vec<String> {
    let n = letters.chars().count();
    if n + 1 < ONE_WRONG {
        return Vec::new();
    }
    let (head, tail) = (letters.chars().take(4), letters.chars().skip(n - 4));
    vec![format!("{ending}<{}", head.collect::<String>()), format!("{ending}>{}", tail.collect::<String>())]
}

/// Where what the user's own rules wrote is in the text.
fn kept(text: &str, keep: &[&str]) -> Vec<Range<usize>> {
    let mut out = Vec::new();
    for k in keep.iter().filter(|k| !k.trim().is_empty()) {
        // A rule starts with a capital where the sentence did.
        let mut chars = k.chars();
        let upper: String = chars.next().into_iter().flat_map(char::to_uppercase).chain(chars).collect();
        for form in [k.to_string(), upper] {
            out.extend(text.match_indices(&form).map(|(i, m)| i..i + m.len()));
        }
    }
    out
}

/// How many letters differ, if at most `most`.
fn distance(a: &[char], b: &[char], most: usize) -> Option<usize> {
    if a.len().abs_diff(b.len()) > most {
        return None;
    }
    let mut row: Vec<usize> = (0..=b.len()).collect();
    for (i, x) in a.iter().enumerate() {
        let mut corner = row[0];
        row[0] = i + 1;
        let mut best = row[0];
        for (j, y) in b.iter().enumerate() {
            let up = row[j + 1];
            row[j + 1] = (corner + usize::from(x != y)).min(up + 1).min(row[j] + 1);
            corner = up;
            best = best.min(row[j + 1]);
        }
        if best > most {
            return None;
        }
    }
    row.last().copied().filter(|d| *d <= most)
}

struct Look<'a> {
    names: &'a Names,
    text: &'a str,
    words: Vec<Word>,
    gaps: Vec<Gap>,
    keep: Vec<Range<usize>>,
    /// Comparisons of misheard names that are left.
    left: usize,
}

/// A spoken ending: the word after which the dot is, and the first word after the ending.
struct Ending {
    dot: usize,
    end: usize,
    endings: Vec<Box<str>>,
}

/// A spoken name: where it begins, and the files it can be.
struct Hit {
    start: usize,
    ids: Vec<u32>,
    /// Every letter was said.
    whole: bool,
}

impl Look<'_> {
    fn word(&self, i: usize) -> &str {
        &self.words[i].lower
    }

    /// The gap before word `i`; the text begins with a stop.
    fn before(&self, i: usize) -> Gap {
        if i == 0 { Gap::Stop } else { self.gaps[i - 1] }
    }

    /// The word before `i` when only a space is between them.
    fn prev(&self, i: usize) -> Option<&str> {
        (self.before(i) == Gap::Space).then(|| self.word(i - 1))
    }

    fn next(&self, i: usize) -> Option<&str> {
        (self.gaps.get(i.checked_sub(1)?) == Some(&Gap::Space)).then(|| self.word(i))
    }

    fn all(&mut self) -> Vec<Fix> {
        let mut fixes: Vec<Fix> = Vec::new();
        let (mut i, mut from) = (0, 0);
        while i < self.words.len() {
            let fix = if let Some(mut e) = self.ending(i, from) {
                // "button dot stories dot tsx": the last ending is the one of the file.
                while let Some(later) = self.ending(e.end - 1, from) {
                    e = later;
                }
                let fix = self.with_ending(from, &e);
                (i, from) = (e.end, e.end);
                fix
            } else {
                i += 1;
                let fix = match self.word(i - 1) {
                    "file" => self.said_file(from, i - 1),
                    "folder" | "directory" => self.said_folder(from, i - 1),
                    _ => None,
                };
                if fix.is_some() {
                    from = i;
                }
                fix
            };
            fixes.extend(fix);
        }
        fixes
    }

    /// An ending said right after word `i`: "dot ts", ".ts", "dot tee ess".
    fn ending(&self, i: usize, from: usize) -> Option<Ending> {
        if i < from || said::sign(self.word(i)).is_some_and(|c| c == '.') {
            return None;
        }
        let first = match self.gaps.get(i)? {
            Gap::Sign('.') => i + 1,
            Gap::Space if self.word(i + 1) == "dot" && self.gaps.get(i + 1) == Some(&Gap::Space) => i + 2,
            _ => return None,
        };
        let known = |e: &str| self.names.endings.contains(e);
        let done = |end: usize| !matches!(self.gaps.get(end - 1), Some(Gap::Sign(_) | Gap::Slash)) || self.dotted(end);
        // Spelled out, the longest that exists: "C P P" is not `.c`.
        let (mut spelled, mut long) = (String::new(), None);
        for end in first + 1..=(first + 5).min(self.words.len()) {
            if end > first + 1 && !matches!(self.gaps[end - 2], Gap::Space | Gap::Sign('.')) {
                break;
            }
            let Some(c) = said::letter(self.word(end - 1)) else { break };
            spelled.push(c);
            if known(&spelled) && done(end) {
                long = Some((end, vec![spelled.as_str().into()]));
            }
        }
        let word = self.word(first);
        let as_word = || {
            let mut e: Vec<Box<str>> = if known(word) { vec![word.into()] } else { Vec::new() };
            let others = said::ending(word).iter().filter(|o| **o != word && known(o));
            e.extend(others.map(|o| Box::from(*o)));
            (!e.is_empty() && done(first + 1)).then_some((first + 1, e))
        };
        let (end, endings) = long.or_else(as_word)?;
        Some(Ending { dot: i, end, endings })
    }

    /// Whether another "dot something" follows word `end - 1`.
    fn dotted(&self, end: usize) -> bool {
        self.gaps.get(end - 1) == Some(&Gap::Sign('.')) && self.ending(end - 1, 0).is_some()
    }

    fn with_ending(&mut self, from: usize, e: &Ending) -> Option<Fix> {
        let text = self.text;
        let whole = self.chunk(self.words[e.dot].start, self.words[e.end - 1].end);
        if whole.contains("://") || whole.contains(['@', '\\', '$', '`']) {
            return None;
        }
        if self.in_code(self.words[e.dot].start) || self.product(e) {
            return None;
        }
        let hit = self.find(from, e)?;
        let (start, write) = if self.after_slash(hit.start) {
            self.with_folders(from, &hit)?
        } else {
            (hit.start, self.names.one_file(&hit.ids)?.to_string())
        };
        let at = self.words[start].start..self.words[e.end - 1].end;
        if text[at.clone()] == write || !self.may_write(&at, hit.whole) {
            return None;
        }
        Some(Fix { at, write })
    }

    fn after_slash(&self, start: usize) -> bool {
        self.before(start) == Gap::Slash || self.prev(start) == Some("slash")
    }

    /// The text around `start..end` up to the next spaces.
    fn chunk(&self, start: usize, end: usize) -> &str {
        let a = self.text[..start].rfind(char::is_whitespace).map_or(0, |i| i + 1);
        let b = self.text[end..].find(char::is_whitespace).map_or(self.text.len(), |i| end + i);
        self.text.get(a..b).unwrap_or("")
    }

    fn in_code(&self, at: usize) -> bool {
        self.text[..at].matches('`').count() % 2 == 1
    }

    /// "Node.js", unless they say it is a file.
    fn product(&self, e: &Ending) -> bool {
        e.endings.iter().any(|x| said::is_product(self.word(e.dot), x))
            && self.next(e.end) != Some("file")
            && self.before(e.dot) != Gap::Slash
    }

    /// The user's own words win: a name may only take one of them in as a part, letter by letter.
    fn may_write(&self, at: &Range<usize>, whole: bool) -> bool {
        self.keep.iter().all(|k| {
            let apart = k.end <= at.start || at.end <= k.start;
            let inside = k.start <= at.start && at.end <= k.end;
            apart || (whole && !inside)
        })
    }

    /// Where a name that ends with word `last` can begin, the longest first.
    fn starts(&self, from: usize, last: usize) -> Vec<usize> {
        let mut out = Vec::new();
        for i in (from..=last).rev().take(LONGEST) {
            if i < last && matches!(self.gaps[i], Gap::Slash | Gap::Stop) || self.word(i) == "slash" {
                break;
            }
            let open = match self.before(i) {
                Gap::Space | Gap::Slash => true,
                Gap::Sign(_) => false,
                Gap::Stop => {
                    let head = &self.text[..self.words[i].start];
                    head.trim_end_matches('_')
                        .chars()
                        .next_back()
                        .is_none_or(|c| c.is_whitespace() || "([{\"'“‘*".contains(c))
                }
            };
            let sign = matches!(said::sign(self.word(i)), Some(c) if c != '_');
            if open && (!sign || i == last) {
                out.push(i);
            }
        }
        out.reverse();
        if out.first().is_some_and(|s| self.after_slash(*s)) {
            // Everything after a slash is the name.
            out.truncate(1);
        }
        out
    }

    fn stem(&self, start: usize, last: usize) -> Stem {
        let mut s = Stem { letters: String::new(), sound: String::new(), count: 0, signs: Vec::new() };
        for i in start..=last {
            if let (true, Gap::Sign(c)) = (i > start, self.before(i)) {
                s.signs.push((s.letters.chars().count(), c));
            }
            let word = self.word(i);
            if let Some(c) = said::sign(word).filter(|_| start < last) {
                s.signs.push((s.letters.chars().count(), c));
                continue;
            }
            s.letters.push_str(word);
            s.sound.push_str(said::sound(word));
            s.count += 1;
        }
        s
    }

    fn find(&mut self, from: usize, e: &Ending) -> Option<Hit> {
        let starts = self.starts(from, e.dot);
        for &start in &starts {
            let stem = self.stem(start, e.dot);
            for (whole, key) in [(true, &stem.letters), (false, &stem.sound)] {
                let ids: Vec<u32> = e
                    .endings
                    .iter()
                    .map(|x| {
                        let key = format!("{key}.{x}");
                        let mut ids = self.names.get(&self.names.exact, &key).to_vec();
                        if !whole {
                            ids.extend(self.names.get(&self.names.sound, &key));
                        }
                        ids
                    })
                    .find(|ids| !ids.is_empty())
                    .unwrap_or_default();
                if ids.is_empty() || (!whole && self.makes_new(start)) {
                    continue;
                }
                let ids = self.settle(ids, &stem);
                return match self.begins_here(start, e, &stem, &starts) {
                    Begins::Yes => Some(Hit { start, ids, whole }),
                    Begins::No => self.misheard(&starts, e),
                    Begins::Unclear => None,
                };
            }
        }
        self.misheard(&starts, e)
    }

    /// With several names of the same letters, the signs that were said decide: `user-service.ts`, not `userService.ts`.
    fn settle(&self, ids: Vec<u32>, stem: &Stem) -> Vec<u32> {
        if stem.signs.is_empty() || self.names.one_file(&ids).is_some() {
            return ids;
        }
        let fits = |id: &&u32| {
            let file = self.names.all[**id as usize].file();
            let file = file.rsplit_once('.').map_or(file, |(s, _)| s);
            let (mut n, mut signs) = (0, Vec::new());
            for c in file.chars() {
                if c.is_alphanumeric() { n += 1 } else { signs.push((n, c)) }
            }
            stem.signs.iter().all(|s| signs.contains(s))
        };
        let some: Vec<u32> = ids.iter().filter(fits).copied().collect();
        if some.is_empty() { ids } else { some }
    }

    fn begins_here(&self, start: usize, e: &Ending, stem: &Stem, starts: &[usize]) -> Begins {
        if self.after_slash(start) {
            return Begins::Yes;
        }
        let before = self.prev(start);
        if stem.count == 1 {
            // "user settings dot ts" is not `settings.ts`.
            return if before.is_none_or(said::leads_in) { Begins::Yes } else { Begins::No };
        }
        if !before.is_none_or(said::leads_in) && self.makes_new(start) {
            // "Create user settings panel dot tsx" is not `SettingsPanel.tsx`.
            return Begins::No;
        }
        if !said::is_order(self.word(start)) || !before.is_none_or(said::before_an_order) {
            return Begins::Yes;
        }
        // "Update user dot ts": an order about `user.ts`, or the file `updateUser.ts`?
        if self.next(e.end).is_some_and(said::says_of_it) {
            return Begins::Yes;
        }
        let rival = starts.iter().filter(|s| **s > start).any(|&s| {
            let shorter = self.stem(s, e.dot).letters;
            e.endings.iter().any(|x| self.names.exact.contains_key(format!("{shorter}.{x}").as_str()))
        });
        if !rival && ["use", "test"].contains(&self.word(start)) { Begins::Yes } else { Begins::Unclear }
    }

    fn makes_new(&self, start: usize) -> bool {
        (start.saturating_sub(4)..start).any(|i| said::makes_new(self.word(i)))
            || (self.prev(start) == Some("to") && (0..start).any(|i| self.word(i) == "rename"))
    }

    /// One wrong letter in a long name, two in a longer one, when no other name is nearly as close.
    fn misheard(&mut self, starts: &[usize], e: &Ending) -> Option<Hit> {
        let names = self.names;
        let mut best: Option<(usize, usize, u32)> = None;
        let mut close: Vec<(usize, u32)> = Vec::new();
        for &start in starts {
            if self.makes_new(start) {
                return None;
            }
            let stem = self.stem(start, e.dot);
            if stem.count == 1 && !self.after_slash(start) && !self.prev(start).is_none_or(said::leads_in) {
                continue;
            }
            let said = stem.letters;
            let a: Vec<char> = said.chars().collect();
            let most = match a.len() {
                TWO_WRONG.. => 2,
                ONE_WRONG.. => 1,
                _ => continue,
            };
            for ending in &e.endings {
                for key in ends(&said, ending) {
                    for &id in names.get(&names.ends, &key) {
                        self.left = self.left.checked_sub(1)?;
                        let name = &names.all[id as usize];
                        let b: Vec<char> = name.letters.chars().collect();
                        // One more than allowed, to see the names that are nearly as close.
                        let Some(d) = distance(&a, &b, most + 1).filter(|_| *name.ending == **ending) else { continue };
                        if d == 0 {
                            // Heard right, and turned down: the name began earlier.
                            continue;
                        }
                        close.push((d, id));
                        // `step2` is not a misheard `step3`, and a wrong first letter is a wrong first word.
                        let digits = |s: &[char]| s.iter().filter(|c| c.is_numeric()).collect::<String>();
                        let sure = d <= most && a.first() == b.first() && digits(&a) == digits(&b);
                        if sure && best.is_none_or(|(least, ..)| d < least) {
                            best = Some((d, start, id));
                        }
                    }
                }
            }
        }
        let (d, start, id) = best?;
        let file = self.names.all[id as usize].file();
        let alone = close.iter().all(|(other, i)| *other > d + 1 || self.names.all[*i as usize].file() == file);
        let ids: Vec<u32> =
            close.iter().filter(|(_, i)| self.names.all[*i as usize].file() == file).map(|c| c.1).collect();
        alone.then_some(Hit { start, ids, whole: false })
    }

    /// "source slash routes slash page dot tsx": every folder that was said must be one the file is in, one after the
    /// other. Returns where the path begins, and as much of it as was said.
    fn with_folders(&self, from: usize, hit: &Hit) -> Option<(usize, String)> {
        let mut ids = hit.ids.clone();
        let (mut start, mut depth) = (hit.start, 0);
        while self.after_slash(start) {
            let last = if self.before(start) == Gap::Slash { start - 1 } else { start.checked_sub(2)? };
            // A slash before the first word, or two in a row: not a path like ours.
            let glued = self.before(start) == Gap::Slash || self.before(start - 1) == Gap::Space;
            if last < from || !glued || self.word(last) == "slash" {
                return None;
            }
            depth += 1;
            let folder = |id: u32| {
                let path = &self.names.all[id as usize].path;
                path.rsplit('/').nth(depth).unwrap_or("")
            };
            let (at, fit) = self.starts(from, last).into_iter().find_map(|s| {
                let said = self.stem(s, last);
                let is = |id: &u32| {
                    let name = folder(*id);
                    let l = letters(name);
                    !l.is_empty()
                        && (l == said.letters || sound_of(parts(name).iter().map(String::as_str)) == said.sound)
                };
                let fit: Vec<u32> = ids.iter().copied().filter(is).collect();
                (!fit.is_empty()).then_some((s, fit))
            })?;
            (start, ids) = (at, fit);
        }
        let tail = |id: u32| {
            let path = &self.names.all[id as usize].path;
            let from = path.rmatch_indices('/').nth(depth).map_or(0, |(i, _)| i + 1);
            &path[from..]
        };
        let first = tail(*ids.first()?);
        ids.iter().all(|i| tail(*i) == first).then(|| (start, first.to_string()))
    }

    /// "the release notes file", also "the docker file": two words or more that are the one name with these letters. The
    /// word "file" goes with them. One word is enough only for a name in capitals, like `README.md`: "the config file"
    /// can be any file.
    fn said_file(&self, from: usize, file: usize) -> Option<Fix> {
        let last = file.checked_sub(1)?;
        let names = self.names;
        self.pointed_at(from, file).into_iter().find_map(|start| {
            let stem = self.stem(start, last);
            let mut ids = names.get(&names.exact, &format!("{}file.", stem.letters));
            let whole_name = !ids.is_empty();
            if !whole_name {
                ids = names.get(&names.letters, &stem.letters);
            }
            let write = names.one_file(&self.settle(ids.to_vec(), &stem))?.to_string();
            let capitals = !write.split('.').next()?.contains(char::is_lowercase);
            if !whole_name && stem.count == 1 && (!capitals || vf_text::everyday(self.word(start))) {
                return None;
            }
            let at = self.words[start].start..self.words[file].end;
            self.may_write(&at, true).then_some(Fix { at, write })
        })
    }

    /// "the meeting notes folder", two words or more.
    fn said_folder(&self, from: usize, folder: usize) -> Option<Fix> {
        let last = folder.checked_sub(1)?;
        self.pointed_at(from, folder).into_iter().find_map(|start| {
            let stem = self.stem(start, last);
            let [write] = self.names.folders.get(stem.letters.as_str())?.as_slice() else { return None };
            let at = self.words[start].start..self.words[last].end;
            let fits = stem.count > 1 && self.text[at.clone()] != **write && self.may_write(&at, true);
            fits.then(|| Fix { at, write: write.to_string() })
        })
    }

    /// Where a name can begin that ends before the word "file" or "folder" at `noun`: after "the", when the word after
    /// it goes on with the sentence.
    fn pointed_at(&self, from: usize, noun: usize) -> Vec<usize> {
        let ends = self.next(noun + 1).is_none_or(said::goes_on) && self.before(noun) == Gap::Space;
        if !ends || self.in_code(self.words[noun].start) {
            return Vec::new();
        }
        let after_the = |s: &usize| self.prev(*s).is_some_and(said::points_at);
        self.starts(from, noun - 1).into_iter().filter(after_the).collect()
    }
}

enum Begins {
    Yes,
    /// The name began earlier, so it is another one.
    No,
    Unclear,
}
