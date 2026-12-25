//! QR codes for a terminal, with the same squares as Paseo's. Codes of one link can differ in how
//! they pack the letters and in their pattern, so this follows the `qrcode` package of npm there.

use qrcode::bits::Bits;
use qrcode::canvas::{Canvas, MaskPattern};
use qrcode::{Color, EcLevel, Version, ec};

const LEVEL: EcLevel = EcLevel::M;
/// Light squares around the code. Scanners need them.
const MARGIN: usize = 4;
/// Black on white, whatever the terminal's colors are.
const COLORS: &str = "\x1b[47m\x1b[30m";
const USUAL_COLORS: &str = "\x1b[0m";
/// From this length on, capital letters and digits take less space in a part of their own.
const WORTH_A_PART: usize = 14;
const PATTERNS: [MaskPattern; 8] = [
    MaskPattern::Checkerboard,
    MaskPattern::HorizontalLines,
    MaskPattern::VerticalLines,
    MaskPattern::DiagonalLines,
    MaskPattern::LargeCheckerboard,
    MaskPattern::Fields,
    MaskPattern::Diamonds,
    MaskPattern::Meadow,
];

/// `None` if the text is too long for a QR code.
pub fn drawn(text: &str) -> Option<String> {
    let squares = Squares::of(text)?;
    let rows = (0..squares.width + 2 * MARGIN).step_by(2).map(|row| {
        let columns = 0..squares.width + 2 * MARGIN;
        let letters = columns.map(|column| {
            match [row, row + 1].map(|row| squares.is_dark_in_margin(row, column)) {
                [true, true] => '█',
                [true, false] => '▀',
                [false, true] => '▄',
                [false, false] => ' ',
            }
        });
        let letters: String = letters.collect();
        format!("{COLORS}{letters}{USUAL_COLORS}")
    });
    Some(rows.collect::<Vec<_>>().join("\n"))
}

struct Squares {
    width: usize,
    /// Row by row.
    dark: Vec<bool>,
}

impl Squares {
    fn of(text: &str) -> Option<Self> {
        let bits = (1..=40).find_map(|version| packed(text, Version::Normal(version)))?;
        let version = bits.version();
        let width = usize::try_from(version.width()).ok()?;
        let (data, correction) =
            ec::construct_codewords(&bits.into_bytes(), version, LEVEL).ok()?;
        let mut canvas = Canvas::new(version, LEVEL);
        canvas.draw_all_functional_patterns();
        canvas.draw_data(&data, &correction);
        let with_pattern = |pattern| {
            let mut canvas = canvas.clone();
            canvas.apply_mask(pattern);
            let colors = canvas.into_colors().into_iter();
            Self {
                width,
                dark: colors.map(|color| color == Color::Dark).collect(),
            }
        };
        PATTERNS
            .map(with_pattern)
            .into_iter()
            .min_by_key(Self::faults)
    }

    fn is_dark(&self, row: usize, column: usize) -> bool {
        self.dark[row * self.width + column]
    }

    fn is_dark_in_margin(&self, row: usize, column: usize) -> bool {
        let inside = |at: usize| at.checked_sub(MARGIN).filter(|at| *at < self.width);
        match (inside(row), inside(column)) {
            (Some(row), Some(column)) => self.is_dark(row, column),
            _ => false,
        }
    }

    /// How hard the code is to scan, by the rules of the standard.
    fn faults(&self) -> usize {
        let all = 0..self.width;
        let rows = all.clone().map(|row| {
            let squares = all.clone().map(|column| self.is_dark(row, column));
            faults_of_line(&squares.collect::<Vec<_>>())
        });
        let columns = all.clone().map(|column| {
            let squares = all.clone().map(|row| self.is_dark(row, column));
            faults_of_line(&squares.collect::<Vec<_>>())
        });
        let is_block = |row: usize, column: usize| {
            let first = self.is_dark(row, column);
            [(row - 1, column), (row, column - 1), (row - 1, column - 1)]
                .iter()
                .all(|&(row, column)| self.is_dark(row, column) == first)
        };
        let blocks = (1..self.width).map(|row| {
            let blocks = (1..self.width).filter(|&column| is_block(row, column));
            3 * blocks.count()
        });
        let dark = self.dark.iter().filter(|dark| **dark).count();
        // In steps of 5 percent away from half.
        let uneven = 10 * (dark * 20).div_ceil(self.dark.len()).abs_diff(10);
        rows.chain(columns).chain(blocks).sum::<usize>() + uneven
    }
}

/// Long runs of one color, and what looks like the corners of a code.
fn faults_of_line(squares: &[bool]) -> usize {
    let runs = squares.chunk_by(|a, b| a == b).map(<[bool]>::len);
    let runs: usize = runs.filter(|run| *run >= 5).map(|run| run - 2).sum();
    let is_corner = |squares: &&[bool]| {
        let bits = squares
            .iter()
            .fold(0, |bits, dark| bits << 1 | u16::from(*dark));
        bits == 0b101_1101_0000 || bits == 0b000_0101_1101
    };
    runs + 40 * squares.windows(11).filter(is_corner).count()
}

/// `None` if the text does not fit into this version.
fn packed(text: &str, version: Version) -> Option<Bits> {
    let is_simple = |byte: &u8| {
        byte.is_ascii_digit() || byte.is_ascii_uppercase() || b" $%*+-./:".contains(byte)
    };
    let mut bits = Bits::new(version);
    let mut waiting = vec![];
    for run in text
        .as_bytes()
        .chunk_by(|a, b| is_simple(a) == is_simple(b))
    {
        if run.len() < WORTH_A_PART || !run.iter().all(is_simple) {
            waiting.extend_from_slice(run);
            continue;
        }
        if !waiting.is_empty() {
            bits.push_byte_data(&std::mem::take(&mut waiting)).ok()?;
        }
        bits.push_alphanumeric_data(run).ok()?;
    }
    if !waiting.is_empty() {
        bits.push_byte_data(&waiting).ok()?;
    }
    bits.push_terminator(LEVEL).ok()?;
    Some(bits)
}

#[cfg(test)]
mod tests {
    use serde_json::Value;

    use super::*;

    /// The links have keys made up for this test. Half of them have a long run of capital letters.
    #[test]
    fn a_code_has_the_same_squares_as_paseos() {
        let original: Value = serde_json::from_str(include_str!("original.json")).unwrap();
        let original = original.as_array().unwrap();
        assert_eq!(original.len(), 6);
        for one in original {
            let link = one["link"].as_str().unwrap();
            assert_eq!(drawn(link).as_deref(), one["qr"].as_str(), "{link}");
        }
        assert_eq!(drawn(&"a".repeat(3000)), None);
    }
}
