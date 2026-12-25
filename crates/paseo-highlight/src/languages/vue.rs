use std::ops::Range;
use std::rc::Rc;

use super::braces::find_closing;
use super::characters::*;
use super::embedded::{self, in_places, read_text, slice, whole};
use crate::lezer::{At, Mixed, Nested};

const OPEN: u16 = b'{' as u16;
const CLOSE: u16 = b'}' as u16;

/// What is between `{{` and `}}`.
fn expressions(text: &[u16]) -> Vec<Range<usize>> {
    let mut found = Vec::new();
    let mut place = 0;
    while let Some(start) = slice(text, place..text.len())
        .windows(2)
        .position(|units| units == [OPEN, OPEN])
    {
        let start = place + start + 2;
        let is_end = |end: usize| text.get(end + 1) == Some(&CLOSE);
        let Some(end) = find_closing(text, start, is_end) else {
            break;
        };
        if end > start {
            found.push(start..end);
        }
        place = end + 2;
    }
    found
}

/// Where the code is in the value of a directive, which can have quotes and spaces around it.
fn directive(value: &[u16]) -> Option<Range<usize>> {
    let is_quote = |unit: &u16| [ch('"'), ch('\'')].contains(&i32::from(*unit));
    let is_quoted = value.len() >= 2 && is_quote(&value[0]) && value.first() == value.last();
    let is_code = |unit: &u16| !is_space(i32::from(*unit));
    let quotes = usize::from(is_quoted);
    let inner = &value[quotes..value.len() - quotes];
    let first = inner.iter().position(is_code)?;
    let last = inner.iter().rposition(is_code)?;
    Some(quotes + first..quotes + last + 1)
}

fn nested(at: At, around: Option<At>, text: &[u16]) -> Option<Nested> {
    let Range { start, end } = at.range();
    match at.name() {
        "Text" | "UnquotedAttributeValue" | "AttributeValue" => {
            let code = slice(text, start..end);
            let places = if let Some(attribute) = around.filter(|it| it.name() == "Attribute") {
                let name = read_text(text, attribute.child("AttributeName")?.range());
                let is_directive = name.starts_with([':', '@', '.'])
                    || name.starts_with("v-")
                    || name.starts_with("V-");
                vec![directive(code).filter(|_| is_directive)?]
            } else if at.name() == "Text" {
                expressions(code)
            } else {
                return None;
            };
            let places = places
                .into_iter()
                .map(|place| start + place.start..start + place.end);
            in_places(embedded::expression, places.collect())
        }
        "StyleText" => Some(whole(embedded::css)),
        "ScriptText" => embedded::of_script(around?, text),
        _ => None,
    }
}

pub fn start(text: Rc<[u16]>) -> Mixed {
    Mixed::new(super::html(Rc::clone(&text)), text, nested)
}
