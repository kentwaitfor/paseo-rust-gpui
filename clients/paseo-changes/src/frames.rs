//! The bytes in which the daemon tells of changes.
//!
//! A revision is a [`Begin`] with the list of all files, some [`Frame::Bodies`] with their lines,
//! and an [`End`].

use paseo_content::changes::Kind;
use paseo_content::diff::{Change, Hunk, Line, Piece, Span};
use paseo_protocol::DiffErrorCode;

use crate::changes::Problem;
use crate::revision::Broken;

const VERSION: u8 = 1;
/// The largest whole number that JavaScript holds exactly.
const LARGEST: u64 = (1 << 53) - 1;

const KINDS: [Kind; 4] = [Kind::Context, Kind::Added, Kind::Removed, Kind::Header];
/// A line of this kind has colors.
const HAS_RUNS: u8 = 128;
/// A renamed file shows as one that was modified.
const CHANGES: [Change; 4] = [
    Change::Added,
    Change::Modified,
    Change::Deleted,
    Change::Modified,
];
const ERRORS: [Option<DiffErrorCode>; 6] = [
    None,
    Some(DiffErrorCode::NOTGITREPO),
    Some(DiffErrorCode::REFNOTFOUND),
    Some(DiffErrorCode::INVALIDCOMPARE),
    Some(DiffErrorCode::TOOMANYSUBSCRIPTIONS),
    Some(DiffErrorCode::UNKNOWN),
];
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

#[derive(Debug)]
pub(crate) struct Told {
    pub(crate) revision: u64,
    pub(crate) frame: Frame,
}

#[derive(Debug)]
pub(crate) enum Frame {
    Begin(Begin),
    Bodies(Vec<(String, Vec<Hunk>)>),
    End(End),
}

#[derive(Debug)]
pub(crate) struct Begin {
    /// The revision whose files count where this one brings no lines. 0 if there is none.
    pub(crate) base: u64,
    pub(crate) entries: Vec<Entry>,
}

#[derive(Debug)]
pub(crate) struct Entry {
    pub(crate) path: String,
    pub(crate) old_path: Option<String>,
    pub(crate) change: Change,
    pub(crate) is_binary: bool,
    pub(crate) additions: u64,
    pub(crate) deletions: u64,
    /// Its lines follow.
    pub(crate) has_body: bool,
}

#[derive(Debug)]
pub(crate) struct End {
    pub(crate) is_too_large: bool,
    /// Files that are too large on their own.
    pub(crate) omitted: Vec<String>,
    pub(crate) problem: Option<Problem>,
}

/// Which subscription these bytes are for.
pub(crate) fn slot(bytes: &[u8]) -> Option<u8> {
    match bytes {
        [0x40..=0x4f, slot, ..] => Some(*slot),
        _ => None,
    }
}

pub(crate) fn read(bytes: &[u8]) -> Result<Told, Broken> {
    let mut left = Reader(bytes);
    let kind = left.byte()?;
    left.byte()?;
    if left.byte()? != VERSION {
        return Err(Broken::new("Unknown diff version"));
    }
    let revision = left.number()?;
    let frame = match kind {
        0x40 => Frame::Begin(left.begin()?),
        0x41 => Frame::Bodies(left.list(|left| Ok((left.text()?, left.list(Reader::hunk)?)))?),
        0x42 => Frame::End(left.end()?),
        _ => return Err(Broken::new("Unknown diff opcode")),
    };
    if left.0.is_empty() {
        Ok(Told { revision, frame })
    } else {
        Err(Broken::new("Trailing bytes"))
    }
}

struct Reader<'a>(&'a [u8]);

impl Reader<'_> {
    fn byte(&mut self) -> Result<u8, Broken> {
        let (first, left) = self
            .0
            .split_first()
            .ok_or_else(|| Broken::new("Truncated diff frame"))?;
        self.0 = left;
        Ok(*first)
    }

    /// Seven bits in each byte, the lowest first.
    fn number(&mut self) -> Result<u64, Broken> {
        let mut number = 0;
        for at in 0..8 {
            let byte = self.byte()?;
            number += u64::from(byte & 127) << (7 * at);
            if number > LARGEST {
                return Err(Broken::new("Integer overflow"));
            }
            if byte < 128 {
                return Ok(number);
            }
        }
        Err(Broken::new("Invalid varint"))
    }

    /// Of things that take at least a byte each.
    fn count(&mut self) -> Result<usize, Broken> {
        let count = usize::try_from(self.number()?).unwrap_or(usize::MAX);
        if count > self.0.len() {
            return Err(Broken::new("Count exceeds frame"));
        }
        Ok(count)
    }

    fn text(&mut self) -> Result<String, Broken> {
        let length = self.count()?;
        let (text, left) = self.0.split_at(length);
        self.0 = left;
        let text = str::from_utf8(text).map_err(|_| Broken::new("Invalid UTF-8"))?;
        Ok(text.to_owned())
    }

    fn list<T>(
        &mut self,
        mut read: impl FnMut(&mut Self) -> Result<T, Broken>,
    ) -> Result<Vec<T>, Broken> {
        // It grows as it is read, because a wrong count must not take all memory.
        let mut list = vec![];
        for _ in 0..self.count()? {
            list.push(read(self)?);
        }
        Ok(list)
    }

    fn one_of<T: Copy>(&mut self, values: &[T]) -> Result<T, Broken> {
        pick(values, self.byte()?)
    }

    fn begin(&mut self) -> Result<Begin, Broken> {
        let base = self.number()?;
        // The commits that it compares, which nobody shows.
        for _ in 0..3 {
            self.text()?;
        }
        let entries = self.list(Self::entry)?;
        Ok(Begin { base, entries })
    }

    fn entry(&mut self) -> Result<Entry, Broken> {
        let entry = Entry {
            path: self.text()?,
            old_path: Some(self.text()?).filter(|path| !path.is_empty()),
            change: self.one_of(&CHANGES)?,
            is_binary: self.one_of(&[false, true])?,
            additions: self.number()?,
            deletions: self.number()?,
            has_body: match self.byte()? {
                0 => false,
                1 => true,
                _ => return Err(Broken::new("Invalid entry body")),
            },
        };
        if entry.is_binary && entry.has_body {
            return Err(Broken::new("Invalid entry body"));
        }
        Ok(entry)
    }

    fn hunk(&mut self) -> Result<Hunk, Broken> {
        let mut span = || {
            Ok(Span {
                start: self.number()?,
                count: self.number()?,
            })
        };
        Ok(Hunk {
            old: span()?,
            new: span()?,
            lines: self.list(Self::line)?,
        })
    }

    fn line(&mut self) -> Result<Line, Broken> {
        let flags = self.byte()?;
        let kind = pick(&KINDS, flags & !HAS_RUNS)?;
        let text = self.text()?;
        let runs = self.list(|left| {
            let style = usize::from(left.byte()?);
            let style = style.checked_sub(1).and_then(|at| STYLES.get(at));
            Ok((style, left.number()?))
        })?;
        let pieces = if flags & HAS_RUNS == 0 {
            if !runs.is_empty() {
                return Err(Broken::new("Runs without flag"));
            }
            vec![]
        } else {
            pieces(&text, &runs)?
        };
        Ok(Line { kind, text, pieces })
    }

    fn end(&mut self) -> Result<End, Broken> {
        let is_too_large = match self.byte()? {
            0 => false,
            1 => true,
            _ => return Err(Broken::new("Unknown flags")),
        };
        let omitted = self.list(Self::text)?;
        let code = self.one_of(&ERRORS)?;
        let message = self.text()?;
        Ok(End {
            is_too_large,
            omitted,
            problem: code.map(|code| Problem { code, message }),
        })
    }
}

fn pick<T: Copy>(values: &[T], at: u8) -> Result<T, Broken> {
    let value = values.get(usize::from(at));
    value
        .copied()
        .ok_or_else(|| Broken::new("Unknown enum value"))
}

/// The daemon counts in units of UTF-16. A run that ends inside a character takes all of it.
fn pieces(text: &str, runs: &[(Option<&&str>, u64)]) -> Result<Vec<Piece>, Broken> {
    let mut left = text;
    // How many units of the last character belong to the next run.
    let mut ahead = 0;
    let mut pieces = Vec::with_capacity(runs.len());
    for (style, units) in runs {
        if *units == 0 {
            return Err(Broken::new("Invalid run length"));
        }
        let mut open = *units;
        let taken = open.min(ahead);
        (open, ahead) = (open - taken, ahead - taken);
        let mut length = 0;
        for character in left.chars() {
            if open == 0 {
                break;
            }
            let wide = character.len_utf16() as u64;
            length += character.len_utf8();
            (open, ahead) = (open.saturating_sub(wide), wide.saturating_sub(open));
        }
        if open > 0 {
            return Err(Broken::new("Runs do not cover line"));
        }
        left = &left[length..];
        if length > 0 {
            pieces.push(Piece {
                length,
                style: style.map(|style| (*style).to_owned()),
            });
        }
    }
    if ahead > 0 || !left.is_empty() {
        return Err(Broken::new("Runs do not cover line"));
    }
    Ok(pieces)
}
