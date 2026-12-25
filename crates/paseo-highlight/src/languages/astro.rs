use std::ops::Range;
use std::rc::Rc;

use super::braces::find_closing;
use super::characters::*;
use super::embedded::{self, in_places, slice, whole};
use crate::lezer::Tree;
use crate::lezer::{At, Mixed, Nested, ReadTree};

const FENCE: &str = "---";
const FENCE_LENGTH: usize = 3;

/// The braces of all expressions in a text, with what is in them.
fn expressions(text: &[u16]) -> Vec<Range<usize>> {
    let mut found = Vec::new();
    let mut place = 0;
    while let Some(start) = next(text, place, ch('{')) {
        let Some(end) = find_closing(text, start + 1, |_| true) else {
            break;
        };
        found.push(start + 1..end);
        place = end + 1;
    }
    found
}

fn next(text: &[u16], from: usize, wanted: i32) -> Option<usize> {
    let rest = slice(text, from..text.len());
    let found = rest.iter().position(|unit| i32::from(*unit) == wanted)?;
    Some(from + found)
}

fn is_fence(text: &[u16], place: usize) -> bool {
    let end = place + FENCE_LENGTH;
    let is_blank =
        |unit: &u16| matches!(i32::from(*unit), NEW_LINE | CARRIAGE_RETURN | SPACE | TAB);
    slice(text, place..end)
        .iter()
        .copied()
        .eq(FENCE.encode_utf16())
        && text.get(end).is_none_or(is_blank)
}

/// The script between two fences at the start of a file, with them.
fn front_matter(text: &[u16]) -> Option<Range<usize>> {
    let start = usize::from(text.first() == Some(&0xfeff));
    if !is_fence(text, start) {
        return None;
    }
    let mut lines = std::iter::successors(next(text, start + FENCE_LENGTH, NEW_LINE), |line| {
        next(text, line + 1, NEW_LINE)
    });
    let end = lines.find(|line| is_fence(text, line + 1))?;
    Some(start..end + 1 + FENCE_LENGTH)
}

/// The file as HTML of the same length: the script at the start is a comment, and there is nothing in expressions
/// that could be a tag.
fn mask(text: &[u16]) -> Vec<u16> {
    let mut masked = text.to_vec();
    let mut start = 0;
    if let Some(Range { start: first, end }) = front_matter(text) {
        for (place, mark) in [(first, "<!--"), (end - FENCE_LENGTH, "-->")] {
            for (unit, c) in masked[place..].iter_mut().zip(mark.encode_utf16()) {
                *unit = c;
            }
        }
        start = end;
    }
    for Range { start: from, end } in expressions(&text[start..]) {
        masked[start + from..start + end].fill(u16::from(b'a'));
    }
    masked
}

fn nested(at: At, around: Option<At>, text: &[u16]) -> Option<Nested> {
    let Range { start, end } = at.range();
    match at.name() {
        "Comment" => {
            let is_fence = |place| {
                slice(text, place..place + 3)
                    .iter()
                    .copied()
                    .eq(FENCE.encode_utf16())
            };
            let script = start + FENCE_LENGTH + 1..end.checked_sub(FENCE_LENGTH)?;
            (is_fence(start) && is_fence(script.end) && !script.is_empty())
                .then(|| in_places(embedded::typescript, vec![script]))?
        }
        "Text" | "UnquotedAttributeValue" | "AttributeValue" => {
            let found = expressions(slice(text, start..end)).into_iter();
            let found = found.filter(|place| !place.is_empty());
            let places = found.map(|place| start + place.start..start + place.end);
            in_places(embedded::tsx, places.collect())
        }
        "StyleText" => Some(whole(embedded::css)),
        "ScriptText" => embedded::of_script(around?, text),
        _ => None,
    }
}

/// Reads all of the HTML, also if only the start is wanted.
struct Whole(Box<dyn ReadTree>);

impl ReadTree for Whole {
    fn advance(&mut self) -> Option<Tree> {
        self.0.advance()
    }

    fn stop_at(&mut self, _: usize) {}
}

pub fn start(text: Rc<[u16]>) -> Mixed {
    let page = super::html(mask(&text).into());
    Mixed::new(Box::new(Whole(page)), text, nested)
}
