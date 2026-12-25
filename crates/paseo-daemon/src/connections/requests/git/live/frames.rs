//! Changed lines as bytes. The numbers and names here are the ones that Paseo's apps know.

use paseo_core::git::{Change, Entry, Hunk, LineKind, Span};
use paseo_protocol::{DiffError, DiffErrorCode};

use crate::adapters::git::diffs::Runs;
use crate::live_diffs::{Begin, End, Lines};

const BEGIN: u8 = 0x40;
const LINES: u8 = 0x41;
const END: u8 = 0x42;
const VERSION: u8 = 1;
const WITH_COLORS: u8 = 128;

/// A frame has no more files once it is this long, in bytes.
const LONG: usize = 256 * 1024;

/// The number of a style is its place here, counted from 1. Others count as none, which is 0.
const STYLES: [&str; 22] = [
    "keyword",
    "comment",
    "string",
    "number",
    "literal",
    "function",
    "definition",
    "class",
    "type",
    "tag",
    "attribute",
    "property",
    "variable",
    "operator",
    "punctuation",
    "regexp",
    "escape",
    "meta",
    "heading",
    "link",
    "diffAddition",
    "diffDeletion",
];

/// Writes the frames for one client. Several files share a frame.
pub struct Batch {
    slot: u8,
    revision: u64,
    count: usize,
    files: Vec<u8>,
    /// How long the files would be in frames of their own.
    size: usize,
}

impl Batch {
    /// The number tells the client what the frames belong to.
    pub fn new(slot: u8) -> Self {
        Self {
            slot,
            revision: 0,
            count: 0,
            files: Vec::new(),
            size: 0,
        }
    }

    fn start(&self, kind: u8, revision: u64) -> Vec<u8> {
        let mut frame = vec![kind, self.slot, VERSION];
        number(&mut frame, revision);
        frame
    }

    pub fn begin(&mut self, begin: &Begin) -> Vec<u8> {
        *self = Self {
            revision: begin.revision,
            ..Self::new(self.slot)
        };
        let mut frame = self.start(BEGIN, begin.revision);
        number(&mut frame, begin.since);
        for place in [&begin.places.from, &begin.places.to, &begin.places.split] {
            text(&mut frame, place);
        }
        count(&mut frame, begin.files.len());
        for (entry, comes) in &*begin.files {
            file(&mut frame, entry, *comes);
        }
        frame
    }

    /// The frame that is full now, if there is one.
    pub fn lines(&mut self, lines: &Lines) -> Vec<Vec<u8>> {
        let mut file = Vec::new();
        text(&mut file, &lines.path);
        count(&mut file, lines.body.hunks.len());
        for (hunk, runs) in &lines.body.hunks {
            write_hunk(&mut file, hunk, runs);
        }
        let size = self.start(LINES, self.revision).len() + 1 + file.len();
        let mut full = Vec::new();
        if self.size + size > LONG {
            full.extend(self.flush());
        }
        self.files.extend(file);
        self.count += 1;
        self.size += size;
        if self.size >= LONG {
            full.extend(self.flush());
        }
        full
    }

    fn flush(&mut self) -> Option<Vec<u8>> {
        let mut frame = self.start(LINES, self.revision);
        let files = std::mem::take(&mut self.files);
        count(&mut frame, std::mem::take(&mut self.count));
        self.size = 0;
        frame.extend(&files);
        (!files.is_empty()).then_some(frame)
    }

    /// The last files and the end.
    pub fn end(&mut self, end: &End, error: Option<&DiffError>) -> Vec<Vec<u8>> {
        let mut frame = self.start(END, end.revision);
        frame.push(u8::from(!end.too_long.is_empty()));
        count(&mut frame, end.too_long.len());
        for path in &*end.too_long {
            text(&mut frame, path);
        }
        frame.push(error.map_or(0, |error| match error.code {
            DiffErrorCode::NOTGITREPO => 1,
            DiffErrorCode::REFNOTFOUND => 2,
            DiffErrorCode::INVALIDCOMPARE => 3,
            DiffErrorCode::TOOMANYSUBSCRIPTIONS => 4,
            DiffErrorCode::UNKNOWN => 5,
        }));
        text(&mut frame, error.map_or("", |error| &error.message));
        self.flush().into_iter().chain([frame]).collect()
    }
}

/// Seven bits in a byte, the lowest first. The eighth says that there are more.
fn number(frame: &mut Vec<u8>, mut value: u64) {
    loop {
        let rest = value >> 7;
        let part = (value & 127) as u8;
        frame.push(if rest > 0 { part | 128 } else { part });
        if rest == 0 {
            return;
        }
        value = rest;
    }
}

fn count(frame: &mut Vec<u8>, count: usize) {
    number(frame, count as u64);
}

fn text(frame: &mut Vec<u8>, text: &str) {
    count(frame, text.len());
    frame.extend(text.as_bytes());
}

fn file(frame: &mut Vec<u8>, entry: &Entry, comes: bool) {
    text(frame, &entry.path);
    text(frame, entry.old_path.as_deref().unwrap_or_default());
    frame.push(match entry.change {
        Change::Added => 0,
        Change::Modified => 1,
        Change::Deleted => 2,
        Change::Renamed => 3,
    });
    frame.push(u8::from(!entry.is_text));
    number(frame, entry.added.into());
    number(frame, entry.deleted.into());
    frame.push(u8::from(comes));
}

fn write_hunk(frame: &mut Vec<u8>, hunk: &Hunk, runs: &Runs) {
    for Span { start, count } in [hunk.old, hunk.new] {
        number(frame, start.into());
        number(frame, count.into());
    }
    count(frame, hunk.lines.len());
    for (line, runs) in hunk.lines.iter().zip(runs) {
        let kind = match line.kind {
            LineKind::Unchanged => 0,
            LineKind::Added => 1,
            LineKind::Removed => 2,
            LineKind::Header => 3,
        };
        frame.push(if runs.is_some() {
            kind | WITH_COLORS
        } else {
            kind
        });
        text(frame, &line.text);
        let runs = runs.iter().flatten().filter(|run| run.length > 0);
        count(frame, runs.clone().count());
        let mut rest = line.text.as_str();
        for run in runs {
            let (part, others) = rest.split_at(run.length);
            rest = others;
            let style = run.styles.as_ref().map(ToString::to_string);
            let place = STYLES
                .iter()
                .position(|name| style.as_deref() == Some(*name));
            // There are fewer than 256.
            frame.push(place.map_or(0, |place| place as u8 + 1));
            // JavaScript counts like this.
            count(frame, part.encode_utf16().count());
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use paseo_core::git::Line;
    use paseo_highlight::Style;

    use super::*;
    use crate::adapters::git::diffs::{Body, Places, Run};

    fn lines(text: &str) -> Lines {
        let line = |kind, text: &str| Line {
            kind,
            text: text.into(),
        };
        let run = |styles, length| Run { styles, length };
        let hunk = Hunk {
            old: Span { start: 1, count: 0 },
            new: Span { start: 1, count: 1 },
            lines: vec![line(LineKind::Header, "@"), line(LineKind::Added, text)],
        };
        let last = text.len() - 1;
        let runs = vec![run(None, last), run(Some(Style::Number.into()), 1)];
        Lines {
            path: "n".into(),
            body: Body {
                hunks: vec![(hunk, vec![None, Some(runs)])],
                size: 0,
            },
        }
    }

    /// The expected bytes come from Paseo 0.22.4.
    #[test]
    fn writes_the_bytes_that_the_apps_read() {
        let entry = Entry {
            path: "n".into(),
            old_path: Some("o".into()),
            change: Change::Renamed,
            is_text: true,
            added: 200,
            deleted: 1,
            facts: String::new(),
        };
        let mut batch = Batch::new(3);
        let begin = batch.begin(&Begin {
            revision: 300,
            since: 2,
            places: Places {
                from: "a".into(),
                to: "b".into(),
                split: String::new(),
            },
            files: Arc::new([(entry, true)]),
        });
        assert_eq!(
            begin,
            [
                64, 3, 1, 172, 2, 2, 1, 97, 1, 98, 0, 1, 1, 110, 1, 111, 3, 0, 200, 1, 1, 1
            ]
        );
        assert!(batch.lines(&lines("😀1")).is_empty());
        let end = End {
            revision: 300,
            too_long: Arc::new(["l".into()]),
            error: None,
        };
        let error = DiffError {
            code: DiffErrorCode::UNKNOWN,
            message: "m".into(),
        };
        let frames: [Vec<u8>; 2] = [
            vec![
                65, 3, 1, 172, 2, 1, 1, 110, 1, 1, 0, 1, 1, 2, 3, 1, 64, 0, 129, 5, 240, 159, 152,
                128, 49, 2, 0, 2, 4, 1,
            ],
            vec![66, 3, 1, 172, 2, 1, 1, 1, 108, 5, 1, 109],
        ];
        assert_eq!(batch.end(&end, Some(&error)), frames);
    }

    #[test]
    fn a_long_file_does_not_wait_for_others() {
        let mut batch = Batch::new(0);
        assert_eq!(batch.lines(&lines("a1")).len(), 0);
        let frames = batch.lines(&lines(&"a".repeat(LONG)));
        assert_eq!(frames.len(), 2);
        assert!(frames[0].len() < 100 && frames[1].len() > LONG);
    }
}
