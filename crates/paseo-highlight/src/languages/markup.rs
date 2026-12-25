//! What the tokenizers of HTML and Svelte have in common.

use std::rc::Rc;

use super::characters::*;
use super::nesting::Nesting;
use crate::lezer::{Input, View};

/// An element that is not closed yet.
pub struct Element {
    name: Rc<str>,
}

pub type Context = Option<Nesting<Element>>;

/// The numbers of the terms in a grammar, and where the languages differ.
pub struct Markup {
    pub start_close_tag: u16,
    pub start_tag: u16,
    pub start_script_tag: u16,
    pub start_style_tag: u16,
    pub start_textarea_tag: u16,
    pub start_self_closing_tag: u16,
    pub mismatched_start_close_tag: u16,
    pub incomplete_tag: u16,
    pub incomplete_close_tag: u16,
    pub missing_close_tag: u16,
    pub comment_content: u16,
    pub element: u16,
    /// Whether spaces can be around the name of a tag.
    pub allows_spaces: bool,
    /// The length of the shortest comment that has text of its own, with the first two characters of its end.
    pub shortest_comment: usize,
}

/// What stands in for the name in `<!` and `<?`.
const DECLARATION: &str = "!";

#[rustfmt::skip]
const SELF_CLOSING: [&str; 18] = [
    "area", "base", "br", "col", "command", "embed", "frame", "hr", "img", "input", "keygen", "link", "meta", "param",
    "source", "track", "wbr", "menuitem",
];
#[rustfmt::skip]
const IMPLICITLY_CLOSED: [&str; 12] = [
    "dd", "li", "optgroup", "option", "p", "rp", "rt", "tbody", "td", "tfoot", "th", "tr",
];

/// The tags that close an open element of this name.
#[rustfmt::skip]
fn closed_by(name: &str) -> &'static [&'static str] {
    match name {
        "dd" | "dt" => &["dd", "dt"],
        "li" => &["li"],
        "option" => &["option", "optgroup"],
        "optgroup" => &["optgroup"],
        "p" => &[
            "address", "article", "aside", "blockquote", "dir", "div", "dl", "fieldset", "footer", "form", "h1", "h2",
            "h3", "h4", "h5", "h6", "header", "hgroup", "hr", "menu", "nav", "ol", "p", "pre", "section", "table", "ul",
        ],
        "rp" | "rt" => &["rp", "rt"],
        "tbody" | "thead" => &["tbody", "tfoot"],
        "td" | "th" => &["td", "th"],
        "tfoot" => &["tbody"],
        "tr" => &["tr"],
        _ => &[],
    }
}

fn is_name(c: i32) -> bool {
    is_letter(c) || [ch('-'), ch('.'), ch(':'), ch('_')].contains(&c) || c >= 161
}

fn is_blank(c: i32) -> bool {
    matches!(c, TAB | NEW_LINE | CARRIAGE_RETURN | SPACE)
}

fn starts_element(term: u16, markup: &Markup) -> bool {
    [
        markup.start_tag,
        markup.start_self_closing_tag,
        markup.start_script_tag,
        markup.start_style_tag,
        markup.start_textarea_tag,
    ]
    .contains(&term)
}

impl Markup {
    /// The name of the tag, empty if there is none.
    fn name_after(&self, input: &mut Input, offset: isize) -> Rc<str> {
        let start = input.pos.wrapping_add_signed(offset);
        if let Some((_, name)) = input.found.as_ref().filter(|(pos, _)| *pos == start) {
            return Rc::clone(name);
        }
        let mut offset = offset;
        while self.allows_spaces && is_blank(input.peek(offset)) {
            offset += 1;
        }
        let mut units = Vec::new();
        while let next = input.peek(offset)
            && is_name(next)
        {
            units.push(next as u16);
            offset += 1;
        }
        let is_declaration = units.is_empty() && [ch('?'), ch('!')].contains(&input.peek(offset));
        let name: Rc<str> = if is_declaration {
            DECLARATION.into()
        } else {
            String::from_utf16_lossy(&units).to_lowercase().into()
        };
        input.found = Some((start, Rc::clone(&name)));
        name
    }

    pub fn shift(&self, around: &Context, term: u16, input: &mut Input) -> Option<Context> {
        starts_element(term, self).then(|| {
            let mut name = self.name_after(input, 1);
            if &*name == DECLARATION {
                name = "".into();
            }
            Some(Nesting::new(around.as_ref(), Element { name }))
        })
    }

    pub fn reduce(&self, around: &Context, term: u16) -> Option<Context> {
        let element = around.as_ref().filter(|_| term == self.element)?;
        Some(element.around().cloned())
    }

    pub fn tag_start(&self, input: &mut Input, view: &View<Context>) {
        let around = view.context().as_ref();
        if input.next != ch('<') {
            if input.next < 0 && around.is_some() {
                input.accept(self.missing_close_tag);
            }
            return;
        }
        input.advance();
        let closes = input.next == ch('/');
        if closes {
            input.advance();
        }
        let name = self.name_after(input, 0);
        if &*name == DECLARATION {
            return;
        }
        if name.is_empty() {
            return input.accept(if closes {
                self.incomplete_close_tag
            } else {
                self.incomplete_tag
            });
        }
        let parent = around.map_or("", |element| &element.name);
        if closes {
            if *name == *parent {
                return input.accept(self.start_close_tag);
            }
            if IMPLICITLY_CLOSED.contains(&parent) {
                return input.accept_at(self.missing_close_tag, -2);
            }
            let mut elements = std::iter::successors(around, |element| element.around());
            if elements.all(|element| element.name != name) {
                input.accept(self.mismatched_start_close_tag);
            }
            return;
        }
        match &*name {
            "script" => input.accept(self.start_script_tag),
            "style" => input.accept(self.start_style_tag),
            "textarea" => input.accept(self.start_textarea_tag),
            name if SELF_CLOSING.contains(&name) => input.accept(self.start_self_closing_tag),
            name if closed_by(parent).contains(&name) => {
                input.accept_at(self.missing_close_tag, -1);
            }
            _ => input.accept(self.start_tag),
        }
    }

    pub fn comment(&self, input: &mut Input) {
        let mut dashes = 0;
        for length in 0.. {
            if input.next < 0 {
                if length > 0 {
                    input.accept(self.comment_content);
                }
                return;
            }
            if input.next == ch('-') {
                dashes += 1;
            } else if input.next == ch('>') && dashes >= 2 {
                if length >= self.shortest_comment {
                    input.accept_at(self.comment_content, -2);
                }
                return;
            } else {
                dashes = 0;
            }
            input.advance();
        }
    }

    /// Reads up to the closing tag, or a line of what is before it.
    pub fn content(&self, input: &mut Input, tag: &str, text: u16, end: u16) {
        let closing = ["</", tag].concat();
        let mut matched = 0;
        // With the spaces.
        let mut matched_length = 0;
        for length in 0isize.. {
            if input.next < 0 {
                if length > 0 {
                    input.accept(text);
                }
                return;
            }
            let expected = closing.as_bytes().get(matched);
            if expected.is_some_and(|c| input.next == i32::from(*c)) {
                matched += 1;
                matched_length += 1;
            } else if self.allows_spaces
                && (matched == 2 || expected.is_none())
                && is_blank(input.next)
            {
                matched_length += 1;
            } else if expected.is_none() && input.next == ch('>') {
                if length > matched_length {
                    input.accept_at(text, -matched_length);
                } else {
                    input.accept_at(end, 2 - matched_length);
                }
                return;
            } else if is_line_break(input.next) && length > 0 {
                return input.accept_at(text, 1);
            } else {
                matched = 0;
                matched_length = 0;
            }
            input.advance();
        }
    }
}

/// Whether the code is in an element where every tag can close itself.
pub fn is_foreign(context: &Context) -> bool {
    std::iter::successors(context.as_ref(), |element| element.around())
        .any(|element| ["svg", "math"].contains(&&*element.name))
}
