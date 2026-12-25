//! Which characters share a cell and how wide they are, as xterm.js's add-on for grapheme clusters
//! decides it. It follows `UnicodeProperties.ts` and `UnicodeGraphemeProvider.ts`.

use super::characters::RANGES;

// How a character breaks clusters. The table has the numbers up to `PICTURE`.
const OTHER: u8 = 0;
const PREPEND: u8 = 1;
const EXTEND: u8 = 2;
const REGIONAL: u8 = 3;
const SPACING_MARK: u8 = 4;
const HANGUL_L: u8 = 5;
const HANGUL_V: u8 = 6;
const HANGUL_T: u8 = 7;
const HANGUL_LV: u8 = 8;
const HANGUL_LVT: u8 = 9;
const JOINER: u8 = 10;
const PICTURE: u8 = 11;
// These only describe the text so far.
const PICTURE_EXTEND: u8 = 12;
const PICTURE_JOINER: u8 = 13;
const INDIC_LINKER: u8 = 14;
const INDIC_CONSONANT: u8 = 15;

/// The variation selector that asks for the colored picture.
const PICTURE_SELECTOR: char = '\u{fe0f}';

/// The text in the cell before the cursor, as far as the next character needs to know it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Cluster {
    ends_with: u8,
    width: usize,
}

impl Cluster {
    /// A character of ASCII.
    pub const PLAIN: Self = Self {
        ends_with: OTHER,
        width: 1,
    };

    /// The number of columns, which is 1 or 2.
    pub fn width(self) -> usize {
        self.width
    }

    /// Whether a character of ASCII would join it.
    pub fn joins_ascii(self) -> bool {
        self.ends_with == PREPEND
    }

    /// The cluster that `character` starts.
    pub fn start(character: char) -> Self {
        let properties = Properties::of(character);
        Self {
            // The Indic kinds count only for text that comes after other text.
            ends_with: properties.breaks,
            width: properties.width(character),
        }
    }

    /// The cluster after `character`, and whether that is still the same one.
    pub fn followed_by(self, character: char) -> (Self, bool) {
        let after = Properties::of(character);
        let kind = after.kind();
        let joins = joins(self.ends_with, kind);
        let width = after.width(character);
        if !joins {
            let ends_with = match after.indic {
                Indic::Linker => INDIC_LINKER,
                _ => kind,
            };
            return (Self { ends_with, width }, false);
        }
        if kind == REGIONAL {
            // The third one of a row starts the next flag.
            let flag = Self {
                ends_with: OTHER,
                width: 2,
            };
            return (flag, true);
        }
        let ends_with = match (self.ends_with, kind) {
            (PICTURE | PICTURE_EXTEND, EXTEND) => PICTURE_EXTEND,
            (PICTURE | PICTURE_EXTEND, JOINER) => PICTURE_JOINER,
            _ if after.indic == Indic::Linker => INDIC_LINKER,
            (INDIC_LINKER, _) if after.indic == Indic::Extend => INDIC_LINKER,
            _ => kind,
        };
        let width = width.max(self.width);
        (Self { ends_with, width }, true)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Indic {
    None,
    Linker,
    Extend,
    Consonant,
}

/// A character's row in the table.
struct Properties {
    breaks: u8,
    is_wide: bool,
    indic: Indic,
}

impl Properties {
    fn of(character: char) -> Self {
        let after = RANGES.partition_point(|&(first, _)| first <= character as u32);
        let byte = RANGES[after - 1].1;
        Self {
            breaks: byte & 0xf,
            is_wide: byte >> 4 & 3 == 3,
            indic: match byte >> 6 {
                0 => Indic::None,
                1 => Indic::Linker,
                2 => Indic::Extend,
                _ => Indic::Consonant,
            },
        }
    }

    fn kind(&self) -> u8 {
        match self.indic {
            Indic::Consonant => INDIC_CONSONANT,
            _ => self.breaks,
        }
    }

    fn width(&self, character: char) -> usize {
        if self.is_wide || character == PICTURE_SELECTOR {
            2
        } else {
            1
        }
    }
}

/// The rules GB6 to GB13 of Unicode's grapheme clusters.
fn joins(before: u8, after: u8) -> bool {
    matches!(
        (before, after),
        (HANGUL_L, HANGUL_L | HANGUL_V | HANGUL_LV | HANGUL_LVT)
            | (HANGUL_LV | HANGUL_V, HANGUL_V | HANGUL_T)
            | (HANGUL_LVT | HANGUL_T, HANGUL_T)
            | (_, EXTEND | JOINER | SPACING_MARK)
            | (PREPEND, _)
            | (INDIC_LINKER, INDIC_CONSONANT)
            | (PICTURE_JOINER, PICTURE)
            | (REGIONAL, REGIONAL)
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The widths of the clusters in a text.
    fn widths(text: &str) -> Vec<usize> {
        let mut widths = vec![];
        let mut last: Option<Cluster> = None;
        for character in text.chars() {
            let (now, joins) = match last {
                Some(last) => last.followed_by(character),
                None => (Cluster::start(character), false),
            };
            if joins {
                widths.pop();
            }
            widths.push(now.width());
            last = Some(now);
        }
        widths
    }

    #[test]
    fn pictures_with_joiners_and_skin_colors_are_one() {
        assert_eq!(widths("👨‍👩‍👧👋🏽a"), [2, 2, 1]);
    }

    #[test]
    fn a_selector_makes_a_narrow_picture_wide() {
        assert_eq!(widths("❤"), [1]);
        assert_eq!(widths("❤\u{fe0f}"), [2]);
    }

    #[test]
    fn two_letters_make_a_flag_and_the_third_starts_the_next() {
        assert_eq!(widths("🇩🇪🇫"), [2, 1]);
    }

    #[test]
    fn indian_and_korean_syllables_are_one() {
        assert_eq!(widths("क्ष"), [1]);
        assert_eq!(widths("\u{1100}\u{1161}\u{11a8}"), [2]);
    }

    #[test]
    fn a_mark_alone_takes_a_column() {
        assert_eq!(widths("\u{301}"), [1]);
    }

    #[test]
    fn only_a_prefix_joins_ascii() {
        assert!(Cluster::start('\u{600}').joins_ascii());
        assert!(!Cluster::PLAIN.joins_ascii());
    }
}
