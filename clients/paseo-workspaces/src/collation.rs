//! The order of names.
//!
//! The original leaves it to the browser, which follows Unicode's rules. This follows them for
//! ASCII. All other characters come after it, in the order of their numbers.

use std::cmp::Ordering;

/// Unicode's order of what is neither a letter nor a digit.
const SIGNS: &str = "\t\n\u{b}\u{c}\r _-,;:!?.'\"()[]{}@*/\\&#%`^+<=>|~$";

/// What a character weighs. Capitals weigh the same as small letters.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Weight<'a> {
    Sign(usize),
    /// Without zeros at the start. A longer one is larger.
    Number(usize, &'a str),
    Letter(char),
}

struct Weights<'a> {
    rest: &'a str,
    joins_digits: bool,
}

impl<'a> Iterator for Weights<'a> {
    type Item = Weight<'a>;

    fn next(&mut self) -> Option<Weight<'a>> {
        loop {
            let first = self.rest.chars().next()?;
            let length = if first.is_ascii_digit() && self.joins_digits {
                let end = self.rest.find(|next: char| !next.is_ascii_digit());
                end.unwrap_or(self.rest.len())
            } else {
                first.len_utf8()
            };
            let (own, rest) = self.rest.split_at(length);
            self.rest = rest;
            if first.is_ascii_digit() {
                let digits = own.trim_start_matches('0');
                return Some(Weight::Number(digits.len(), digits));
            }
            if let Some(place) = SIGNS.find(first) {
                return Some(Weight::Sign(place));
            }
            // Unicode passes over the other control characters.
            if !first.is_ascii_control() {
                return Some(Weight::Letter(first.to_ascii_lowercase()));
            }
        }
    }
}

fn weights(rest: &str, joins_digits: bool) -> Weights<'_> {
    Weights { rest, joins_digits }
}

/// The order of names that people gave: "a2" comes before "A10".
pub(crate) fn by_name(left: &str, right: &str) -> Ordering {
    weights(left, true).cmp(weights(right, true))
}

/// The order of any text, where capitals count as small letters.
pub(crate) fn by_letters(left: &str, right: &str) -> Ordering {
    weights(left, false).cmp(weights(right, false))
}

/// The order of any text. Small letters come first where nothing else differs.
pub(crate) fn by_text(left: &str, right: &str) -> Ordering {
    let capitals = |text: &str| {
        let seen = text.chars().filter(|own| !is_passed_over(*own));
        seen.map(|own| own.is_ascii_uppercase()).collect::<Vec<_>>()
    };
    by_letters(left, right).then_with(|| capitals(left).cmp(&capitals(right)))
}

fn is_passed_over(own: char) -> bool {
    own.is_ascii_control() && !SIGNS.contains(own)
}
