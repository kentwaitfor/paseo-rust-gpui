//! Reads Markdown in two steps, like the original: blocks line by line, and then the text in them.

mod blocks;
mod elements;
mod inline;
mod leaf;
mod line;
mod links;
#[rustfmt::skip]
mod nodes;

pub use blocks::Markdown;

use super::characters::*;

/// What Markdown takes for a space.
fn is_blank(c: i32) -> bool {
    matches!(c, SPACE | TAB | NEW_LINE | CARRIAGE_RETURN)
}

/// The unit at this place, or -1 after the end.
fn at(text: &[u16], place: usize) -> i32 {
    text.get(place).map_or(-1, |unit| i32::from(*unit))
}

fn skip_blanks(text: &[u16], place: usize) -> usize {
    let rest = text.get(place..).unwrap_or_default();
    let count = rest.iter().take_while(|unit| is_blank(i32::from(**unit)));
    place + count.count()
}

/// Goes back over blanks, but not further than `start`.
fn skip_blanks_back(text: &[u16], place: usize, start: usize) -> usize {
    let blanks = text[start..place].iter().rev();
    let count = blanks.take_while(|unit| is_blank(i32::from(**unit)));
    place - count.count()
}
