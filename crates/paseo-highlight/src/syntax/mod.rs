//! What an editor asks about code: which brackets belong together, how far a line is indented, how a comment is written,
//! and where a part of the code begins and ends. It answers as the languages of Paseo do in CodeMirror.

mod brackets;
mod comments;
mod indenting;
mod moving;
mod parts;

use std::ops::Range;

use crate::Language;
use crate::languages;
use crate::lezer::Nodes;
use crate::parsed::Parsed;
use crate::stream::Tokens;

pub use brackets::Brackets;
pub use comments::Comments;
pub use indenting::{Break, Indent};
pub use parts::{Element, Part};

/// How much is read before it asks whether to go on.
const READS_PER_STEP: usize = 200;

/// Code that was read. All places in it are in bytes. Its lines have to end with a line feed.
pub struct Syntax {
    code: Code,
    language: Option<Language>,
    structure: Structure,
}

enum Structure {
    /// It has no language.
    Plain,
    Tree(Nodes),
    Tokens(Tokens),
}

impl Syntax {
    /// Reads code, but gives up as soon as `is_cancelled` says so, which it is asked between short steps.
    pub fn read_unless(
        code: &str,
        language: Option<Language>,
        mut is_cancelled: impl FnMut() -> bool,
    ) -> Option<Self> {
        let code = Code(code.encode_utf16().collect());
        let Some(known) = language else {
            return Some(Self {
                code,
                language,
                structure: Structure::Plain,
            });
        };
        let mut reading = languages::start(known, code.0.as_slice().into());
        let parsed = loop {
            if is_cancelled() {
                return None;
            }
            if let Some(parsed) = (0..READS_PER_STEP).find_map(|_| reading.advance()) {
                break parsed;
            }
        };
        let structure = match parsed {
            Parsed::Tree(tree) => Structure::Tree(Nodes::new(tree)),
            Parsed::Tokens(tokens) => Structure::Tokens(tokens),
        };
        Some(Self {
            code,
            language,
            structure,
        })
    }
}

/// Text in UTF-16, because the original counts in it.
struct Code(Vec<u16>);

/// How many bytes a unit needs. Half of a pair needs half of them.
const fn bytes(unit: u16) -> usize {
    match unit {
        0..0x80 => 1,
        0x80..0x800 | 0xd800..0xe000 => 2,
        _ => 3,
    }
}

impl Code {
    fn len(&self) -> usize {
        self.0.len()
    }

    /// The unit at a place in bytes.
    fn unit(&self, place: usize) -> usize {
        let mut left = place;
        let units = self.0.iter().take_while(|unit| {
            let is_before = left > 0;
            left = left.saturating_sub(bytes(**unit));
            is_before
        });
        units.count()
    }

    fn place(&self, unit: usize) -> usize {
        self.0[..unit].iter().map(|unit| bytes(*unit)).sum()
    }

    fn places(&self, units: Range<usize>) -> Range<usize> {
        let start = self.place(units.start);
        let length: usize = self.0[units].iter().map(|unit| bytes(*unit)).sum();
        start..start + length
    }

    fn line_start(&self, unit: usize) -> usize {
        let before = self.0[..unit].iter().rposition(|unit| *unit == LINE_FEED);
        before.map_or(0, |feed| feed + 1)
    }

    fn line_end(&self, unit: usize) -> usize {
        let after = self.0[unit..].iter().position(|unit| *unit == LINE_FEED);
        after.map_or(self.len(), |feed| unit + feed)
    }

    fn text(&self, units: Range<usize>) -> String {
        String::from_utf16_lossy(&self.0[units])
    }

    /// Where the next letter is, or the end.
    fn after_spaces(&self, units: Range<usize>) -> usize {
        let is_space = |unit: &u16| char::from_u32((*unit).into()).is_some_and(is_space);
        let letter = self.0[units.clone()]
            .iter()
            .position(|unit| !is_space(unit));
        letter.map_or(units.end, |letter| units.start + letter)
    }
}

const LINE_FEED: u16 = b'\n' as u16;

/// What a space is in JavaScript's patterns.
pub(crate) fn is_space(letter: char) -> bool {
    letter == '\u{feff}' || letter != '\u{85}' && letter.is_whitespace()
}
