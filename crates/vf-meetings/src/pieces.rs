//! What a transcript has so far, one JSON line for each piece, so a job that is cut off goes on where it stopped.
use serde::{Deserialize, Serialize};
use std::fs::{File, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use vf_core::{Channel, Language, ModelId, Piece, RecordingId, Result, TimedText, remove_inside};

/// What the pieces belong to. With another file, model or language the transcript starts over.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Of {
    pub audio: PathBuf,
    pub bytes: u64,
    pub model: ModelId,
    pub language: Language,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
struct Line {
    ch: Channel,
    upto: u64,
    /// This side is complete.
    done: bool,
    segments: Vec<TimedText>,
}

#[derive(Debug, Default, PartialEq)]
pub struct Side {
    pub upto: u64,
    pub done: bool,
    pub segments: Vec<TimedText>,
}

pub struct Pieces {
    /// `None` when it can't be written. The job goes on without.
    file: Option<File>,
    lines: Vec<Line>,
}

fn path(dir: &Path, id: RecordingId) -> PathBuf {
    dir.join(format!("{}.pieces", id.0))
}

/// Where they are written anew before they take the place of `path`.
fn new(path: &Path) -> PathBuf {
    path.with_extension("pieces-new")
}

/// Deletes the pieces of a transcript that is saved or not wanted any more.
pub fn forget_pieces(dir: &Path, id: RecordingId) {
    let path = path(dir, id);
    for file in [&new(&path), &path] {
        if let Err(e) = remove_inside(dir, file) {
            log::warn!("recording {}: deleting its pieces: {e}", id.0);
        }
    }
}

fn line(value: &impl Serialize) -> Result<String> {
    Ok(serde_json::to_string(value)? + "\n")
}

/// The pieces in `text`, up to the first line that was cut off.
fn parse(text: &str, of: &Of) -> Vec<Line> {
    let mut lines = text.split_inclusive('\n').filter(|l| l.ends_with('\n'));
    if lines.next().and_then(|l| serde_json::from_str::<Of>(l).ok()).as_ref() != Some(of) {
        return Vec::new();
    }
    lines.map_while(|l| serde_json::from_str(l).ok()).collect()
}

impl Pieces {
    pub fn open(dir: &Path, id: RecordingId, of: &Of) -> Pieces {
        let path = path(dir, id);
        let lines = std::fs::read_to_string(&path).map_or_else(|_| Vec::new(), |text| parse(&text, of));
        let write = || -> Result<File> {
            // Written anew without a torn last line. Until the rename, the old file counts.
            let new = new(&path);
            let mut text = line(of)?;
            for l in &lines {
                text += &line(l)?;
            }
            std::fs::write(&new, text)?;
            std::fs::rename(&new, &path)?;
            Ok(OpenOptions::new().append(true).open(&path)?)
        };
        let file = write().inspect_err(|e| log::warn!("recording {}: its pieces are not saved: {e:#}", id.0)).ok();
        if !lines.is_empty() {
            log::info!("recording {}: its transcript goes on after {} pieces", id.0, lines.len());
        }
        Pieces { file, lines }
    }

    pub fn side(&self, ch: Channel) -> Side {
        let mut side = Side::default();
        for l in self.lines.iter().filter(|l| l.ch == ch) {
            (side.upto, side.done) = (l.upto, l.done);
            side.segments.extend(l.segments.iter().cloned());
        }
        side
    }

    pub fn add(&mut self, ch: Channel, piece: &Piece) {
        self.write(&Line { ch, upto: piece.upto, done: false, segments: piece.segments.clone() });
    }

    pub fn done(&mut self, ch: Channel, upto: u64) {
        self.write(&Line { ch, upto, done: true, segments: Vec::new() });
    }

    fn write(&mut self, l: &Line) {
        let Some(file) = &mut self.file else { return };
        if let Err(e) = line(l).and_then(|text| Ok(file.write_all(text.as_bytes())?)) {
            log::warn!("saving a piece of a transcript: {e:#}");
            // A line may be torn now, and nothing after it would be read.
            self.file = None;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ID: RecordingId = RecordingId(7);

    fn of(bytes: u64) -> Of {
        Of { audio: "a.wav".into(), bytes, model: ModelId("m".into()), language: Language::Code("en".into()) }
    }

    fn piece(upto: u64, text: &str) -> Piece {
        Piece { upto, progress: 0.5, segments: vec![TimedText { start_ms: 0, end_ms: upto / 16, text: text.into() }] }
    }

    fn texts(p: &Pieces, ch: Channel) -> Vec<String> {
        p.side(ch).segments.into_iter().map(|t| t.text).collect()
    }

    #[test]
    fn a_job_that_was_cut_off_goes_on_from_its_last_whole_piece() {
        let dir = std::env::temp_dir().join(format!("vf-pieces-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let mut p = Pieces::open(&dir, ID, &of(10));
        assert_eq!(p.side(Channel::Left), Side::default());
        p.add(Channel::Left, &piece(160, "one"));
        p.add(Channel::Left, &piece(320, "two"));
        p.done(Channel::Left, 400);
        p.add(Channel::Right, &piece(160, "three"));
        drop(p);
        let file = path(&dir, ID);
        let whole = std::fs::read_to_string(&file).unwrap();

        // Killed in the middle of a line, then twice in a row.
        std::fs::write(&file, format!("{whole}{{\"ch\":\"Right\",\"up")).unwrap();
        for _ in 0..2 {
            let p = Pieces::open(&dir, ID, &of(10));
            assert_eq!(
                (texts(&p, Channel::Left), p.side(Channel::Left).done),
                (vec!["one".into(), "two".into()], true)
            );
            assert_eq!((p.side(Channel::Right).upto, p.side(Channel::Right).done), (160, false));
        }
        let mut p = Pieces::open(&dir, ID, &of(10));
        p.add(Channel::Right, &piece(320, "four"));
        drop(p);
        assert_eq!(texts(&Pieces::open(&dir, ID, &of(10)), Channel::Right), ["three", "four"]);

        assert_eq!(Pieces::open(&dir, ID, &of(11)).side(Channel::Left), Side::default(), "the audio changed");
        assert_eq!(Pieces::open(&dir, ID, &of(10)).side(Channel::Left), Side::default(), "and that started it over");
        // A crash before the rename leaves the new one behind, with the same words in it.
        let unnamed = dir.join("7.pieces-new");
        assert_eq!(unnamed, new(&file));
        std::fs::write(&unnamed, &whole).unwrap();
        forget_pieces(&dir, ID);
        assert!(!file.exists() && !unnamed.exists());
        forget_pieces(&dir, ID);

        let mut nowhere = Pieces::open(&dir.join("missing"), ID, &of(10));
        nowhere.add(Channel::Left, &piece(160, "one"));
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
