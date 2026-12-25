//! The languages that can be inside others, and what decides on them.

use std::ops::Range;
use std::rc::Rc;
use std::sync::OnceLock;

use super::{Tables, css, javascript, read};
use crate::lezer::{At, Grammar, Nested, ReadTree, Start};

type Reader = Box<dyn ReadTree>;
type Ranges = Vec<Range<usize>>;

pub fn css(text: Rc<[u16]>, ranges: Ranges) -> Reader {
    static TABLES: Tables<css::Context> = OnceLock::new();
    read(&TABLES, &css::SPEC, &[], text, ranges)
}

pub fn javascript(text: Rc<[u16]>, ranges: Ranges) -> Reader {
    static TABLES: Tables<javascript::Context> = OnceLock::new();
    read(&TABLES, &javascript::SPEC, &[], text, ranges)
}

pub fn jsx(text: Rc<[u16]>, ranges: Ranges) -> Reader {
    static TABLES: Tables<javascript::Context> = OnceLock::new();
    read(&TABLES, &javascript::SPEC, &["jsx"], text, ranges)
}

pub fn typescript(text: Rc<[u16]>, ranges: Ranges) -> Reader {
    static TABLES: Tables<javascript::Context> = OnceLock::new();
    read(&TABLES, &javascript::SPEC, &["ts"], text, ranges)
}

pub fn tsx(text: Rc<[u16]>, ranges: Ranges) -> Reader {
    static TABLES: Tables<javascript::Context> = OnceLock::new();
    read(&TABLES, &javascript::SPEC, &["ts", "jsx"], text, ranges)
}

/// One expression of JavaScript.
pub fn expression(text: Rc<[u16]>, ranges: Ranges) -> Reader {
    static TABLES: Tables<javascript::Context> = OnceLock::new();
    TABLES.get_or_init(|| {
        Grammar::new(&javascript::SPEC, &[]).with_top(javascript::SINGLE_EXPRESSION)
    });
    read(&TABLES, &javascript::SPEC, &[], text, ranges)
}

pub fn whole(start: Start) -> Nested {
    Nested {
        start,
        overlay: None,
    }
}

/// None if there is no place.
pub fn in_places(start: Start, places: Ranges) -> Option<Nested> {
    (!places.is_empty()).then_some(Nested {
        start,
        overlay: Some(places),
    })
}

/// Reads a part of the code. If it ends before it starts, there is nothing.
pub fn slice(text: &[u16], range: Range<usize>) -> &[u16] {
    text.get(range).unwrap_or_default()
}

pub fn read_text(text: &[u16], range: Range<usize>) -> String {
    String::from_utf16_lossy(slice(text, range))
}

/// The value of an attribute, with its quotes.
pub fn value(attribute: At) -> Option<At> {
    let value = attribute.child("AttributeValue");
    value.or_else(|| attribute.child("UnquotedAttributeValue"))
}

/// What the script of a page in HTML is written in. None if it has a source elsewhere.
pub fn of_script(element: At, text: &[u16]) -> Option<Nested> {
    let tag = element.child("OpenTag");
    let attributes: Vec<(String, String)> = tag
        .into_iter()
        .flat_map(At::children)
        .filter(|attribute| attribute.name() == "Attribute")
        .filter_map(|attribute| {
            let name = read_text(text, attribute.child("AttributeName")?.range());
            let value = value(attribute).map(|value| read_text(text, value.range()));
            let value = value.unwrap_or_default();
            let value = value.strip_prefix(['"', '\'']).unwrap_or(&value);
            let value = value.strip_suffix(['"', '\'']).unwrap_or(value);
            Some((name.to_lowercase(), value.to_lowercase()))
        })
        .collect();
    // The last one with a name counts.
    let get = |wanted: &str| {
        let found = attributes.iter().rfind(|(name, _)| name == wanted);
        found.map(|(_, value)| &**value).filter(|it| !it.is_empty())
    };
    if get("src").is_some() {
        return None;
    }
    let language = get("lang").or(get("type")).unwrap_or_default();
    Some(whole(if language.contains("tsx") {
        tsx
    } else if language.contains("typescript") || language == "ts" {
        typescript
    } else if language.contains("jsx") {
        jsx
    } else {
        javascript
    }))
}
