use crate::languages::characters::*;
pub use crate::languages::markup::Context;
use crate::languages::markup::{Markup, is_foreign};
use crate::lezer::{Input, Tracker, View};

const END_TAG: u16 = 4;
const SELF_CLOSING_END_TAG: u16 = 5;

const HTML: Markup = Markup {
    start_close_tag: 11,
    start_tag: 6,
    start_script_tag: 7,
    start_style_tag: 8,
    start_textarea_tag: 9,
    start_self_closing_tag: 10,
    mismatched_start_close_tag: 13,
    incomplete_tag: 14,
    incomplete_close_tag: 15,
    missing_close_tag: 58,
    comment_content: 59,
    element: 21,
    allows_spaces: false,
    shortest_comment: 3,
};

pub const ELEMENT_CONTEXT: Tracker<Context> = Tracker {
    start: || None,
    shift: |around, term, input, _| HTML.shift(around, term, input),
    reduce: |around, term, _, _| HTML.reduce(around, term),
    hash: None,
};

pub fn tag_start(input: &mut Input, view: &View<Context>) {
    HTML.tag_start(input, view);
}

pub fn comment_content(input: &mut Input, _: &View<Context>) {
    HTML.comment(input);
}

pub fn script_tokens(input: &mut Input, _: &View<Context>) {
    HTML.content(input, "script", 55, 1);
}

pub fn style_tokens(input: &mut Input, _: &View<Context>) {
    HTML.content(input, "style", 56, 2);
}

pub fn textarea_tokens(input: &mut Input, _: &View<Context>) {
    HTML.content(input, "textarea", 57, 3);
}

pub fn end_tag(input: &mut Input, view: &View<Context>) {
    if input.next == ch('/') && input.peek(1) == ch('>') {
        let closes_itself = is_foreign(view.context());
        input.accept_at(
            if closes_itself {
                SELF_CLOSING_END_TAG
            } else {
                END_TAG
            },
            2,
        );
    } else if input.next == ch('>') {
        input.accept_at(END_TAG, 1);
    }
}
