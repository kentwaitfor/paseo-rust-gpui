use crate::languages::characters::*;
use crate::languages::nesting::Nesting;
use crate::lezer::{Input, Tracker, View};

const START_TAG: u16 = 1;
const START_CLOSE_TAG: u16 = 2;
const MISSING_CLOSE_TAG: u16 = 3;
const MISMATCHED_START_CLOSE_TAG: u16 = 4;
const INCOMPLETE_START_CLOSE_TAG: u16 = 5;
const COMMENT_CONTENT: u16 = 36;
const PI_CONTENT: u16 = 37;
const CDATA_CONTENT: u16 = 38;
const ELEMENT: u16 = 11;

/// An element that is not closed yet.
pub struct Element {
    name: Vec<i32>,
}

pub type Context = Option<Nesting<Element>>;

pub const ELEMENT_CONTEXT: Tracker<Context> = Tracker {
    start: || None,
    shift: |around, term, input, _| {
        (term == START_TAG).then(|| {
            let name = tag_name_after(input, 1);
            Some(Nesting::new(around.as_ref(), Element { name }))
        })
    },
    reduce: |around, term, _, _| match around {
        Some(element) if term == ELEMENT => Some(element.around().cloned()),
        _ => None,
    },
    hash: None,
};

fn is_name(c: i32) -> bool {
    is_letter(c) || [ch('-'), ch('.'), ch(':'), ch('_')].contains(&c) || c >= 161
}

fn is_space(c: i32) -> bool {
    matches!(c, TAB | NEW_LINE | CARRIAGE_RETURN | SPACE)
}

fn tag_name_after(input: &mut Input, mut offset: isize) -> Vec<i32> {
    while is_space(input.peek(offset)) {
        offset += 1;
    }
    (offset..)
        .map(|at| input.peek(at))
        .take_while(|c| is_name(*c))
        .collect()
}

pub fn start_tag(input: &mut Input, view: &View<Context>) {
    if input.next != ch('<') {
        return;
    }
    input.advance();
    if input.next == ch('/') {
        input.advance();
        let name = tag_name_after(input, 0);
        if name.is_empty() {
            return input.accept(INCOMPLETE_START_CLOSE_TAG);
        }
        let mut around = view.context().as_ref();
        if around.is_some_and(|element| element.name == name) {
            return input.accept(START_CLOSE_TAG);
        }
        while let Some(element) = around {
            if element.name == name {
                return input.accept_at(MISSING_CLOSE_TAG, -2);
            }
            around = element.around();
        }
        input.accept(MISMATCHED_START_CLOSE_TAG);
    } else if input.next != ch('!') && input.next != ch('?') {
        input.accept(START_TAG);
    }
}

fn scan_to(input: &mut Input, term: u16, end: &str) {
    let mut is_empty = true;
    while input.next >= 0
        && !(0..)
            .zip(end.chars())
            .all(|(at, c)| input.peek(at) == ch(c))
    {
        input.advance();
        is_empty = false;
    }
    if !is_empty {
        input.accept(term);
    }
}

pub fn comment_content(input: &mut Input, _: &View<Context>) {
    scan_to(input, COMMENT_CONTENT, "-->");
}

pub fn pi_content(input: &mut Input, _: &View<Context>) {
    scan_to(input, PI_CONTENT, "?>");
}

pub fn cdata_content(input: &mut Input, _: &View<Context>) {
    scan_to(input, CDATA_CONTENT, "]]>");
}
