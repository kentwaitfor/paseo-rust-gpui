//! Breaks a line into the parts that are shown below each other.

use std::ops::Range;

use super::clusters;
use super::shaping::{self, Ruler};

const TAB: usize = 4;
const SPACES: &str = "    ";
/// Up to so many letters, the break is searched in the order in which joined letters are narrower.
const FIRST_LOOK: usize = 64;

/// A part of a line that is not wrapped any more.
#[derive(Debug, Clone, PartialEq)]
pub struct Fragment {
    /// Which part of the line it is.
    pub range: Range<usize>,
    /// What it shows, with spaces for tabs.
    pub text: String,
    pub width: f64,
    pub letters: Vec<Letter>,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Letter {
    /// Where it starts in the line, and in what the fragment shows.
    pub start: usize,
    pub shown: usize,
    pub width: f64,
}

impl Fragment {
    /// Where each letter starts and ends in the line, and how wide it is.
    pub fn letters(&self) -> impl Iterator<Item = (Range<usize>, f64)> {
        let ends = self.letters.iter().skip(1).map(|letter| letter.start);
        let ends = ends.chain([self.range.end]);
        let letters = self.letters.iter().zip(ends);
        letters.map(|(letter, end)| (letter.start..end, letter.width))
    }

    /// How wide the letters are that are completely in a part of the line.
    pub fn width_of(&self, part: Range<usize>) -> f64 {
        let within = |letter: &Range<usize>| part.start <= letter.start && letter.end <= part.end;
        self.letters()
            .filter(|(letter, _)| within(letter))
            .fold(0., |width, (_, letter)| width + letter)
    }

    /// The place between letters that is closest to `x`, and where the letter starts that is there.
    pub fn closest(&self, x: f64) -> (usize, usize) {
        let mut end = 0.;
        let letters = self.letters.iter().map(|letter| {
            end += letter.width;
            (letter, end - letter.width)
        });
        let letters: Vec<_> = letters.collect();
        let closest = letters
            .iter()
            .find(|(letter, start)| x <= start + letter.width / 2.);
        let on = letters
            .iter()
            .find(|(letter, start)| x < start + letter.width)
            .or(letters.last());
        (
            closest.map_or(self.range.end, |(letter, _)| letter.start),
            on.map_or(self.range.start, |(letter, _)| letter.start),
        )
    }
}

/// The letters of a line as they are shown, and where each starts.
pub(crate) struct Shown<'a> {
    pub(crate) starts: Vec<usize>,
    pub(crate) letters: Vec<&'a str>,
    end: usize,
}

impl<'a> Shown<'a> {
    pub(crate) fn new(line: &'a str) -> Self {
        let mut shown = Self {
            starts: Vec::new(),
            letters: Vec::new(),
            end: line.len(),
        };
        let (mut at, mut column) = (0, 0);
        while at < line.len() {
            let end = clusters::next(line, at);
            let letter = match &line[at..end] {
                "\t" => &SPACES[column % TAB..],
                letter => letter,
            };
            shown.starts.push(at);
            shown.letters.push(letter);
            column += if &line[at..end] == "\t" {
                letter.len()
            } else {
                1
            };
            at = end;
        }
        shown
    }

    pub(crate) fn fragment(&self, part: Range<usize>, ruler: &impl Ruler) -> Fragment {
        let letters = &self.letters[part.clone()];
        let starts = &self.starts[part.clone()];
        let ends = shaping::ends(ruler, letters);
        let (mut before, mut shown) = (0., 0);
        let measured = starts.iter().zip(letters).zip(&ends);
        let measured = measured.map(|((start, letter), end)| {
            let measured = Letter {
                start: *start,
                shown,
                width: end - before,
            };
            (before, shown) = (*end, shown + letter.len());
            measured
        });
        let start = starts.first().copied().unwrap_or(0);
        let end = if part.is_empty() {
            start
        } else {
            self.starts.get(part.end).copied().unwrap_or(self.end)
        };
        Fragment {
            range: start..end,
            text: letters.concat(),
            letters: measured.collect(),
            width: ends.last().copied().unwrap_or(0.),
        }
    }

    /// How many letters fit from `start` on, at least one.
    fn fitting(&self, start: usize, room: f64, may_join: bool, ruler: &impl Ruler) -> usize {
        let rest = &self.letters[start..];
        let fits = |count: usize| shaping::width(ruler, &rest[..count]) <= room;
        let mut fitting = 1;
        let mut low = 1;
        let mut high = rest.len().min(FIRST_LOOK);
        if !may_join || high < rest.len() {
            while fits(high) {
                fitting = high;
                low = high + 1;
                if high == rest.len() {
                    break;
                }
                high = rest.len().min(high * 2);
            }
        }
        while low <= high {
            let middle = low.midpoint(high);
            if fits(middle) || middle == 1 {
                fitting = middle;
                low = middle + 1;
            } else {
                high = middle - 1;
            }
        }
        fitting
    }
}

/// What a line shows, with spaces for tabs.
pub fn shown(line: &str) -> String {
    if line.contains('\t') {
        Shown::new(line).letters.concat()
    } else {
        line.to_owned()
    }
}

/// The parts of a line, each no wider than `room` if there is one.
pub fn fragments(line: &str, room: Option<f64>, ruler: &impl Ruler) -> Vec<Fragment> {
    let shown = Shown::new(line);
    let count = shown.letters.len();
    let Some(room) = room.filter(|_| count > 0) else {
        return vec![shown.fragment(0..count, ruler)];
    };
    let may_join = shaping::may_join(line);
    let mut fragments = Vec::new();
    let mut start = 0;
    while start < count {
        let end = start + shown.fitting(start, room, may_join, ruler);
        fragments.push(shown.fragment(start..end, ruler));
        start = end;
    }
    fragments
}
