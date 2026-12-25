use crate::languages::characters::*;
pub use crate::languages::markup::Context;
use crate::languages::markup::Markup;
use crate::lezer::{Input, Tracker, View};

const LONG_EXPRESSION: u16 = 13;
const SHORT_EXPRESSION: u16 = 14;

const SVELTE: Markup = Markup {
    start_close_tag: 9,
    start_tag: 4,
    start_script_tag: 5,
    start_style_tag: 6,
    start_textarea_tag: 7,
    start_self_closing_tag: 8,
    mismatched_start_close_tag: 11,
    incomplete_tag: 4,
    incomplete_close_tag: 12,
    missing_close_tag: 148,
    comment_content: 149,
    element: 67,
    allows_spaces: true,
    shortest_comment: 4,
};

pub const ELEMENT_CONTEXT: Tracker<Context> = Tracker {
    start: || None,
    shift: |around, term, input, _| SVELTE.shift(around, term, input),
    reduce: |around, term, _, _| SVELTE.reduce(around, term),
    hash: None,
};

pub fn tag_start(input: &mut Input, view: &View<Context>) {
    SVELTE.tag_start(input, view);
}

pub fn comment_content(input: &mut Input, _: &View<Context>) {
    SVELTE.comment(input);
}

pub fn script_tokens(input: &mut Input, _: &View<Context>) {
    SVELTE.content(input, "script", 145, 1);
}

pub fn style_tokens(input: &mut Input, _: &View<Context>) {
    SVELTE.content(input, "style", 146, 2);
}

pub fn textarea_tokens(input: &mut Input, _: &View<Context>) {
    SVELTE.content(input, "textarea", 147, 3);
}

/// What a character of an expression is in, if it is no code. As in the original, a comment can start in a text.
#[derive(Default)]
struct Skipped {
    comment: Option<Comment>,
    quote: Option<i32>,
    is_escaped: bool,
}

enum Comment {
    Line,
    Block,
}

impl Skipped {
    /// Whether the next character is in a comment or a text, or starts one.
    fn takes(&mut self, input: &mut Input) -> bool {
        let next = input.next;
        let slash = ch('/');
        match self.comment {
            Some(Comment::Line) => {
                if next == NEW_LINE {
                    self.comment = None;
                }
                return true;
            }
            Some(Comment::Block) => {
                if next == ch('*') && input.peek(1) == slash {
                    self.comment = None;
                }
                return true;
            }
            None if next == slash && input.peek(1) == slash => self.comment = Some(Comment::Line),
            None if next == slash && input.peek(1) == ch('*') => {
                self.comment = Some(Comment::Block)
            }
            None => {}
        }
        if self.comment.is_some() {
            return true;
        }
        if let Some(quote) = self.quote {
            if self.is_escaped {
                self.is_escaped = false;
            } else if next == ch('\\') {
                self.is_escaped = true;
            } else if next == quote {
                self.quote = None;
            }
            return true;
        }
        if [ch('"'), ch('\''), ch('`')].contains(&next) {
            self.quote = Some(next);
        }
        self.quote.is_some()
    }
}

/// Reads JavaScript up to the bracket that closes what is around it. A short expression ends at a space or a
/// comma too.
fn read_expression(input: &mut Input, term: u16, is_short: bool) {
    if [ch(':'), ch('#'), ch('@'), ch('/')].contains(&input.next) {
        return;
    }
    let mut skipped = Skipped::default();
    let mut open: Vec<char> = Vec::new();
    for length in 0.. {
        if input.next < 0 {
            if length > 0 {
                input.accept(term);
            }
            return;
        }
        if skipped.takes(input) {
            input.advance();
            continue;
        }
        let next = u8::try_from(input.next).map_or('\0', char::from);
        if open.is_empty() && (matches!(next, '}' | ')' | ']') || is_short && next == ',') {
            return input.accept(term);
        }
        let closed = match next {
            '(' | '[' | '{' => {
                open.push(next);
                None
            }
            ')' => Some('('),
            ']' => Some('['),
            '}' => Some('{'),
            _ => None,
        };
        let place = closed.and_then(|closed| open.iter().rposition(|known| *known == closed));
        if let Some(place) = place {
            open.truncate(place);
        }
        if is_short && length > 0 && open.is_empty() && is_any_space(input.next) {
            return input.accept(term);
        }
        input.advance();
    }
}

pub fn long_expression(input: &mut Input, _: &View<Context>) {
    read_expression(input, LONG_EXPRESSION, false);
}

pub fn short_expression(input: &mut Input, _: &View<Context>) {
    read_expression(input, SHORT_EXPRESSION, true);
}
