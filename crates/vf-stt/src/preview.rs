//! The words the pill shows while somebody talks. They only show that VoiceFlow hears: the text of a take never comes
//! from here, and nothing here changes how a take is decoded.
//!
//! The audio since `from` (the window) is decoded again and again while it grows. A word is given out once two decodes
//! in a row agree on it, and is never taken back. The window starts anew at a pause, so it stays short. The decode that
//! ends a window hears its words whole, so all of them count.
use crate::worker::RATE;
use std::ops::Range;
use std::time::Duration;

/// Less voice than this is not worth a look. A cough and a click are shorter.
const MIN_VOICE: usize = RATE / 2;
/// Silence that ends a phrase.
const PAUSE: usize = RATE * 3 / 10;
/// Audio kept after the voice when the window is cut in a pause.
const PAD: usize = RATE * 15 / 100;
/// Audio kept before the first voice, which the gate notices a little late.
const LEAD: usize = RATE * 3 / 10;
/// After a silence this long the next window starts with the voice.
const LULL: usize = RATE * 3 / 2;
/// A window this long is cut at its last pause, and one twice as long anywhere.
const LONG: usize = 5 * RATE;
/// Between the end of a decode and the start of the next one, however fast they are.
const REST: Duration = Duration::from_millis(450);
/// After a decode there is rest for this many times as long as it took: a quarter of the time at most.
const SHARE: u32 = 3;
/// A slower decode could keep a release waiting, since an engine can't always stop at once. After two in a row this
/// computer shows no words: one is only a busy moment.
/// The end-to-end checks need the words on any machine, and some of GitHub's take a little longer than that.
const SLOW: Duration = Duration::from_millis(if cfg!(all(feature = "e2e", not(test))) { 1_000 } else { 300 });
const TOO_SLOW: u8 = 2;

/// How fast this computer is, kept from one take to the next.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Pace {
    /// The last decode.
    took: Duration,
    /// Slow decodes in a row. At TOO_SLOW a take shows no words until one long window was decoded fast enough.
    slow: u8,
}

/// What to decode now.
#[derive(Debug, Clone, PartialEq)]
pub struct Look {
    pub audio: Range<usize>,
    /// The window ends here, and the next one starts.
    last: bool,
}

pub struct Preview {
    pace: Pace,
    from: usize,
    /// The ends of the frames with a voice in the window.
    voice: Vec<usize>,
    frame: usize,
    /// Where the last pause in the window is, if it had one.
    pause: Option<usize>,
    /// What the last decode of this window heard.
    heard: Vec<String>,
    /// The words of this window that were given out.
    shown: Vec<String>,
    /// The last decode reached this far.
    to: usize,
    /// Decodes that heard the end of the phrase, with silence after it.
    ended: u8,
    not_before: Duration,
    over: bool,
    looks: u32,
    slowest: Duration,
    /// The full stop after the last word given out. A decode ends with one wherever the voice pauses, so it waits for the
    /// next word to show whether a sentence ended.
    stop: String,
}

impl Preview {
    pub fn new(pace: Pace, frame: usize) -> Preview {
        Preview {
            pace,
            from: 0,
            voice: Vec::new(),
            frame,
            pause: None,
            heard: Vec::new(),
            shown: Vec::new(),
            to: 0,
            ended: 0,
            not_before: pace.took * SHARE,
            over: false,
            looks: 0,
            slowest: Duration::ZERO,
            stop: String::new(),
        }
    }

    pub fn pace(&self) -> Pace {
        self.pace
    }

    /// The voice gate judged the frame that ends at `end`.
    pub fn frame(&mut self, end: usize, voice: bool) {
        if voice {
            if self.voice.last().is_some_and(|last| end - last >= LULL) {
                self.voice.clear();
                self.heard.clear();
                self.shown.clear();
                self.pause = None;
            }
            if self.voice.is_empty() {
                self.from = self.from.max(end.saturating_sub(self.frame + LEAD));
            }
            self.voice.push(end);
            self.ended = 0;
        } else if let Some(&last) = self.voice.last()
            && end - last >= PAUSE
        {
            self.pause = Some(last + PAD);
        }
    }

    /// What to decode when the take is `now` old and has `len` samples, if it is time. `quietest` finds the best place to
    /// cut the given audio when nobody paused.
    pub fn due(&self, now: Duration, len: usize, quietest: impl FnOnce(Range<usize>) -> usize) -> Option<Look> {
        let last = *self.voice.last()?;
        if self.over || now < self.not_before || self.voice.len() * self.frame < MIN_VOICE {
            return None;
        }
        // New words, or silence after old ones that nobody confirmed yet.
        let news = last > self.to || (self.ended < 2 && after(&self.shown, &self.heard).0 < self.heard.len());
        let long = len - self.from;
        if self.pace.slow >= TOO_SLOW {
            return (news && long >= LONG).then_some(Look { audio: self.from..self.from + LONG, last: false });
        }
        if news && long >= LONG {
            let cut = match self.pause.filter(|p| p - self.from >= LONG / 2) {
                Some(p) => Some(p),
                None if long >= 2 * LONG => Some(quietest(self.from..self.from + 2 * LONG)),
                None => None,
            };
            if let Some(cut) = cut {
                return Some(Look { audio: self.from..cut, last: true });
            }
        }
        news.then_some(Look { audio: self.from..len, last: false })
    }

    /// The answer to `look`, which came when the take was `now` old. Returns the words to add, with the spaces between
    /// them, or nothing.
    pub fn answer(&mut self, look: Look, text: &str, took: Duration, now: Duration) -> String {
        self.pace = Pace { took, slow: if took > SLOW { TOO_SLOW.min(self.pace.slow + 1) } else { 0 } };
        self.not_before = now + REST.max(took * SHARE);
        self.looks += 1;
        self.slowest = self.slowest.max(took);
        self.over = self.pace.slow >= TOO_SLOW;
        if self.over {
            return String::new();
        }
        let mut words = split(text);
        self.to = look.audio.end;
        if look.last {
            let new = self.turn(look.audio.end, words);
            return self.give(new);
        }
        let silence = self.voice.last().map_or(0, |v| look.audio.end.saturating_sub(*v));
        if silence >= PAUSE {
            self.ended += 1;
        }
        let (at, _) = after(&self.shown, &words);
        let (before, _) = after(&self.shown, &self.heard);
        // The last word may be half a word while the voice goes on.
        let whole = words.len() - usize::from(silence < PAUSE && !words.is_empty());
        let agreed = words[at.min(whole)..whole].iter().zip(&self.heard[before..]);
        let agreed = agreed.take_while(|(a, b)| bare(a) == bare(b)).count();
        let new = words[at..at + agreed].to_vec();
        self.heard = std::mem::take(&mut words);
        self.shown.extend(new.iter().cloned());
        self.give(new)
    }

    fn give(&mut self, new: Vec<String>) -> String {
        let mut text = new.concat();
        let Some(first) = text.chars().find(|c| c.is_alphanumeric()) else { return String::new() };
        let stop = std::mem::take(&mut self.stop);
        if !first.is_lowercase() {
            text.insert_str(0, &stop);
        }
        self.stop = text.split_off(text.trim_end_matches(['.', '!', '?', '…', '。', '؟', '۔', '।']).len());
        text
    }

    /// The decode did not run to its end.
    pub fn stopped(&mut self, now: Duration) {
        self.not_before = now + REST;
    }

    /// Something is wrong with the engine. The take will find out by itself.
    pub fn failed(&mut self) {
        self.over = true;
    }

    /// For the log: how this computer kept up, and no words.
    pub fn report(&self) -> String {
        let slow = if self.pace.slow >= TOO_SLOW { ", too slow to show words" } else { "" };
        format!("{} looks for the pill, the slowest took {} ms{slow}", self.looks, self.slowest.as_millis())
    }

    /// Ends the window at `cut`, where `words` is all that was said before it.
    fn turn(&mut self, cut: usize, words: Vec<String>) -> Vec<String> {
        let (at, unlike) = after(&self.shown, &words);
        let (past, tail_unlike) = after(&words, &self.shown);
        let next = after(&words, &self.heard).0;
        self.heard.drain(..next);
        let new = if !words.is_empty() && past < self.shown.len() && tail_unlike < unlike {
            // Words from behind the cut were given out already. The next window hears them again.
            self.shown.drain(..past);
            Vec::new()
        } else {
            self.shown.clear();
            words[at..].to_vec()
        };
        self.from = cut;
        self.voice.retain(|v| *v > cut);
        (self.pause, self.ended) = (None, 0);
        new
    }
}

/// Writing that puts no spaces between words. Each character stands for itself.
fn unspaced(c: char) -> bool {
    matches!(c, '\u{0E00}'..='\u{0EFF}' | '\u{1000}'..='\u{109F}' | '\u{1780}'..='\u{17FF}' | '\u{3040}'..='\u{30FF}' | '\u{3400}'..='\u{9FFF}' | '\u{20000}'..='\u{3FFFF}')
}

/// The words of `text`, each with the space or the sign that goes before it: "e-mail" is " e" and "-mail", so it can go
/// on after an " e" that was given out.
fn split(text: &str) -> Vec<String> {
    let mut words: Vec<String> = Vec::new();
    let mut before = ' ';
    let text = text.trim();
    let space = text.chars().next().filter(|c| !unspaced(*c)).map(|_| ' ');
    for c in space.into_iter().chain(text.chars()) {
        let starts = c.is_whitespace() != before.is_whitespace() && c.is_whitespace()
            || c.is_alphanumeric() && (unspaced(c) || unspaced(before));
        if c.is_alphanumeric()
            && let Some(w) = words.last_mut()
            && let Some(at) =
                w.rfind(char::is_alphanumeric).map(|at| at + w[at..].chars().next().map_or(0, char::len_utf8))
            && at < w.len()
            && !w[at..].contains(['\'', '’', ' '])
        {
            let sign = w.split_off(at);
            words.push(sign);
        }
        match words.last_mut() {
            Some(w) if !starts || w.trim().is_empty() => w.push(c),
            _ => words.push(c.into()),
        }
        before = c;
    }
    // Signs alone belong to the word before them.
    let mut out: Vec<String> = Vec::with_capacity(words.len());
    for w in words {
        match out.last_mut() {
            Some(last) if bare(&w).is_empty() => last.push_str(&w),
            _ => out.push(w),
        }
    }
    out
}

/// A word as it is compared: decodes of the same audio differ in capitals and signs.
fn bare(word: &str) -> String {
    word.chars().filter(|c| c.is_alphanumeric()).flat_map(char::to_lowercase).collect()
}

/// How many words of `text` say what all of `said` says, and how many letters differ. Letters are compared and not
/// words: "every day" is "everyday".
fn after(said: &[String], text: &[String]) -> (usize, usize) {
    let said: Vec<char> = said.iter().flat_map(|w| bare(w).chars().collect::<Vec<_>>()).collect();
    // The letters by which `said` differs from the text so far, for each of its beginnings.
    let mut row: Vec<usize> = (0..=said.len()).collect();
    let mut best = (0, said.len());
    for (i, word) in text.iter().enumerate() {
        for c in bare(word).chars() {
            let mut diagonal = row[0];
            row[0] += 1;
            for (j, s) in said.iter().enumerate() {
                let same = diagonal + usize::from(*s != c);
                diagonal = row[j + 1];
                row[j + 1] = same.min(diagonal + 1).min(row[j] + 1);
            }
        }
        // Of two equally good places the later one: a word left out is better than a word twice.
        if row[said.len()] <= best.1 && !said.is_empty() {
            best = (i + 1, row[said.len()]);
        }
    }
    best
}

#[cfg(test)]
mod tests {
    use super::*;

    const FRAME: usize = 512;
    const STEP: usize = RATE / 10;

    /// Someone says one word every 400 ms, except in the pauses. Decodes take `took`.
    struct Talk {
        preview: Preview,
        /// The words, and the sample at which each one ends.
        said: Vec<(usize, String)>,
        len: usize,
        frames: usize,
        now: Duration,
        took: Duration,
        out: Vec<(Duration, String)>,
        looks: Vec<Look>,
        /// Changes what a decode hears, given its number and its words.
        ear: fn(usize, Vec<String>) -> Vec<String>,
    }

    const WORD: usize = RATE * 4 / 10;

    impl Talk {
        fn new(took_ms: u64) -> Talk {
            Talk {
                preview: Preview::new(Pace::default(), FRAME),
                said: vec![],
                len: 0,
                frames: 0,
                now: Duration::ZERO,
                took: Duration::from_millis(took_ms),
                out: vec![],
                looks: vec![],
                ear: |_, w| w,
            }
        }

        fn hear(&mut self, samples: usize, voice: bool) {
            for _ in 0..samples / STEP {
                self.len += STEP;
                while (self.frames + 1) * FRAME <= self.len {
                    self.frames += 1;
                    self.preview.frame(self.frames * FRAME, voice);
                }
                self.now = self.now.max(Duration::from_secs_f64(self.len as f64 / RATE as f64));
                self.look();
            }
        }

        fn look(&mut self) {
            let Some(look) = self.preview.due(self.now, self.len, |r| r.start + r.len() * 3 / 4 / WORD * WORD) else {
                return;
            };
            let inside = |(end, _): &&(usize, String)| *end > look.audio.start + WORD / 2 && *end <= look.audio.end;
            let heard = self.said.iter().filter(inside).map(|(_, w)| w.clone()).collect();
            let text = (self.ear)(self.looks.len(), heard).join(" ");
            self.looks.push(look.clone());
            self.now += self.took;
            let words = self.preview.answer(look, &text, self.took, self.now);
            if !words.is_empty() {
                self.out.push((self.now, words));
            }
        }

        fn say(&mut self, text: &str) -> &mut Talk {
            for w in text.split(' ') {
                self.said.push((self.len + WORD, w.into()));
                self.hear(WORD, true);
            }
            self
        }

        fn pause(&mut self, ms: usize) -> &mut Talk {
            self.hear(ms * RATE / 1000, false);
            self
        }

        fn shown(&self) -> String {
            self.out.iter().map(|(_, w)| w.as_str()).collect::<String>().trim().into()
        }
    }

    fn numbers(from: usize, to: usize) -> String {
        (from..to).map(|i| format!("w{i}")).collect::<Vec<_>>().join(" ")
    }

    #[test]
    fn words_come_soon_and_go_on_coming() {
        for took in [20, 100, 300] {
            let mut t = Talk::new(took);
            t.say(&numbers(0, 100)).pause(6_000);
            assert_eq!(t.shown(), numbers(0, 100), "{took} ms");
            assert!(t.out[0].0 <= Duration::from_millis(2_600), "{took} ms: {:?}", t.out[0]);
            let longest = t.out.windows(2).map(|w| w[1].0 - w[0].0).max().unwrap();
            assert!(longest <= Duration::from_millis(3_000), "{took} ms: {longest:?}");
        }
    }

    #[test]
    fn nothing_is_said_twice_or_lost_where_the_window_is_cut() {
        for pause in [300, 700, 1_400, 4_000] {
            let mut t = Talk::new(60);
            for i in 0..8 {
                t.say(&numbers(i * 9, i * 9 + 9)).pause(pause);
            }
            t.pause(2_000);
            assert_eq!(t.shown(), numbers(0, 72), "pauses of {pause} ms");
            assert!(t.looks.iter().all(|l| l.audio.len() <= 2 * LONG), "{:?}", t.looks);
        }
    }

    #[test]
    fn a_word_is_shown_once_two_decodes_agree_and_never_changes() {
        let mut t = Talk::new(60);
        // Each decode writes the last two words in its own way, and signs and capitals differ all the time.
        t.ear = |n, mut w| {
            let len = w.len();
            if n < 7 {
                w.iter_mut().skip(len.saturating_sub(2)).for_each(|w| w.push_str(&format!("x{n}")));
            }
            w.iter_mut().for_each(|w| *w = if n % 2 == 0 { w.to_uppercase() } else { format!("{w},") });
            w
        };
        t.say(&numbers(0, 11)).pause(2_000);
        assert!(!t.shown().contains('x') && !t.shown().contains('X'), "{}", t.shown());
        assert_eq!(bare(&t.shown()), bare(&numbers(0, 11)));
    }

    #[test]
    fn a_word_that_changes_after_it_was_shown_is_not_shown_again() {
        let mut t = Talk::new(60);
        t.ear = |n, w| {
            let all = w.join(" ");
            let all = if n > 8 { all.replace("everyday", "every day").replace("there", "they're in") } else { all };
            all.split(' ').map(String::from).collect()
        };
        t.say("look at the everyday things over there and then go on with them as before").pause(2_000);
        assert_eq!(t.shown(), "look at the everyday things over there and then go on with them as before");
    }

    #[test]
    fn silence_and_a_click_are_not_looked_at() {
        let mut t = Talk::new(60);
        t.pause(9_000);
        t.hear(RATE / 5, true);
        t.pause(9_000);
        assert_eq!(t.looks, []);
        t.say(&numbers(0, 9)).pause(1_500);
        let looks = t.looks.len();
        assert_eq!(t.shown(), numbers(0, 9));
        t.pause(60_000);
        assert_eq!(t.looks.len(), looks, "nobody talks any more");
        assert!(t.looks[0].audio.start > 17 * RATE, "without the silence before the voice: {:?}", t.looks[0]);
    }

    #[test]
    fn a_quarter_of_the_time_at_most() {
        for took in [50, 200, 300] {
            let mut t = Talk::new(took);
            t.say(&numbers(0, 150));
            let spent = t.took * t.looks.len() as u32;
            assert!(spent * 4 <= t.now + t.took * 4, "{spent:?} of {:?}", t.now);
        }
    }

    #[test]
    fn a_slow_computer_shows_no_words_until_it_is_fast_again() {
        let mut t = Talk::new(900);
        t.say(&numbers(0, 40));
        assert_eq!((t.shown(), t.looks.len()), (String::new(), 2));
        // The next takes only time one look, and go on if it was fast.
        let mut slow = Talk::new(900);
        slow.preview = Preview::new(t.preview.pace(), FRAME);
        slow.say(&numbers(0, 40));
        assert_eq!((slow.shown(), slow.looks.len()), (String::new(), 1));
        let mut fast = Talk::new(100);
        fast.preview = Preview::new(slow.preview.pace(), FRAME);
        fast.say(&numbers(0, 40)).pause(2_000);
        assert_eq!(fast.shown(), numbers(0, 40));
        assert!(fast.out[0].0 > Duration::from_secs(5), "{:?}", fast.out[0]);
    }

    #[test]
    fn one_slow_look_does_not_end_the_words() {
        let mut t = Talk::new(100);
        t.say(&numbers(0, 10));
        t.took = Duration::from_millis(900);
        t.say(&numbers(10, 12));
        t.took = Duration::from_millis(100);
        t.say(&numbers(12, 40)).pause(2_000);
        assert_eq!(t.shown(), numbers(0, 40));
    }

    #[test]
    fn a_full_stop_is_shown_only_where_a_sentence_ends() {
        let mut t = Talk::new(60);
        // As the model does: whatever it hears ends with one.
        t.ear = |_, mut w| {
            if let Some(last) = w.last_mut()
                && !last.ends_with('.')
            {
                last.push('.');
            }
            w
        };
        t.say("the search got better").pause(500).say("and the rest did not").pause(500).say("Now go on,").pause(500);
        t.say("he said").pause(2_000);
        assert_eq!(t.shown(), "the search got better and the rest did not. Now go on, he said");
    }

    #[test]
    fn a_word_that_grows_a_second_half_is_not_said_twice() {
        let mut t = Talk::new(60);
        t.say("send it to my").pause(100);
        t.ear = |_, w| {
            w.join(" ").replace("personal mail", "personal-mail.example.org").split(' ').map(String::from).collect()
        };
        t.say("personal mail and to the office as well").pause(2_000);
        assert_eq!(t.shown(), "send it to my personal-mail.example.org and to the office as well");
    }

    #[test]
    fn a_text_falls_into_words_in_any_writing() {
        for (text, want) in [
            ("Look at the test.", vec![" Look", " at", " the", " test."]),
            (" well - no ... ", vec![" well -", " no ..."]),
            ("把Git合并。", vec!["把", "Git", "合", "并。"]),
            ("これは test です", vec!["こ", "れ", "は", " test", " で", "す"]),
            (
                "My e-mail isn't a.b@c.org, is it?",
                vec![" My", " e", "-mail", " isn't", " a", ".b", "@c", ".org,", " is", " it?"],
            ),
            ("", vec![]),
        ] {
            assert_eq!(split(text), want);
        }
    }
}
