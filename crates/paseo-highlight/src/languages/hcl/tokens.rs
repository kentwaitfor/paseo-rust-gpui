use std::rc::Rc;

use crate::languages::characters::*;
use crate::languages::letters::Letters;
use crate::languages::nesting::Nesting;
use crate::lezer::{Input, Tracker, View};

const QUOTE_START: u16 = 1;
const QUOTE_END: u16 = 2;
const VALUE_START: u16 = 3;
const VALUE_END: u16 = 4;
const DIRECTIVE_START: u16 = 5;
const DIRECTIVE_END: u16 = 6;
const HEREDOC_NAME: u16 = 7;
const TEXT: u16 = 105;

#[derive(Clone, PartialEq, Eq)]
enum Kind {
    Top,
    /// In quotes.
    Quoted,
    /// In `${}`.
    Value,
    /// In `%{}`.
    Directive,
    /// Up to a line with only this name.
    Heredoc(Rc<[i32]>),
}

pub struct Part {
    kind: Kind,
    hash: u32,
}

pub type Context = Nesting<Part>;

fn context(parent: Option<&Context>, kind: Kind) -> Context {
    let around = parent.map_or(0, |parent| parent.hash.wrapping_add(parent.hash) << 8);
    let (number, name) = match &kind {
        Kind::Top => (0, 0),
        Kind::Quoted => (1, 0),
        Kind::Value => (2, 0),
        Kind::Directive => (4, 0),
        Kind::Heredoc(name) => (8, hash(name)),
    };
    let hash = around.wrapping_add(number << 4).wrapping_add(name);
    Nesting::new(parent, Part { kind, hash })
}

fn hash(name: &[i32]) -> u32 {
    name.iter().fold(0, |hash: u32, unit| {
        (hash << 5).wrapping_sub(hash).wrapping_add(*unit as u32)
    })
}

pub const TRACK_TEMPLATE: Tracker<Context> = Tracker {
    start: || context(None, Kind::Top),
    reduce: |_, _, _, _| None,
    shift: |around, term, input, view| {
        let kind = match term {
            QUOTE_START => Kind::Quoted,
            VALUE_START => Kind::Value,
            DIRECTIVE_START => Kind::Directive,
            HEREDOC_NAME if !matches!(around.kind, Kind::Heredoc(_)) => {
                let length = view.pos().saturating_sub(input.pos) as isize;
                Kind::Heredoc((0..length).map(|offset| input.peek(offset)).collect())
            }
            QUOTE_END | VALUE_END | DIRECTIVE_END | HEREDOC_NAME => {
                return around.around().cloned();
            }
            _ => return None,
        };
        Some(context(Some(around), kind))
    },
    hash: Some(|part| part.hash),
};

/// Accepts a single character.
fn accept_one(input: &mut Input, term: u16) {
    input.advance();
    input.accept(term);
}

pub fn scan_quoted_template_start(input: &mut Input, view: &View<Context>) {
    let is_start = input.next == ch('"') && view.context().kind != Kind::Quoted;
    if is_start && view.can_shift(QUOTE_START) {
        accept_one(input, QUOTE_START);
    }
}

pub fn scan_quoted_template_end(input: &mut Input, view: &View<Context>) {
    let is_end = input.next == ch('"') && view.context().kind == Kind::Quoted;
    if is_end && view.can_shift(QUOTE_END) {
        accept_one(input, QUOTE_END);
    }
}

pub fn scan_template_interpolation_end(input: &mut Input, view: &View<Context>) {
    let is_end = input.next == ch('}') && view.context().kind == Kind::Value;
    if is_end && view.can_shift(VALUE_END) {
        accept_one(input, VALUE_END);
    }
}

pub fn scan_template_directive_end(input: &mut Input, view: &View<Context>) {
    let is_end = input.next == ch('}') && view.context().kind == Kind::Directive;
    if is_end && view.can_shift(DIRECTIVE_END) {
        accept_one(input, DIRECTIVE_END);
    }
}

pub fn scan_template_interpolation_start(input: &mut Input, view: &View<Context>) {
    let is_marker = input.next == ch('$') && view.context().kind != Kind::Value;
    if is_marker && view.can_shift(VALUE_START) && view.can_shift(TEXT) {
        read_marker(input, VALUE_START);
    }
}

pub fn scan_template_directive_start(input: &mut Input, view: &View<Context>) {
    let is_marker = input.next == ch('%') && view.context().kind != Kind::Directive;
    if is_marker && view.can_shift(DIRECTIVE_START) && view.can_shift(TEXT) {
        read_marker(input, DIRECTIVE_START);
    }
}

/// Reads `${`, or `$${`, which is text. In `$$${` the first `$` is text and the rest is `$${`.
fn read_marker(input: &mut Input, start: u16) {
    let marker = input.next;
    let next = input.advance();
    if next == ch('{') {
        return accept_one(input, start);
    }
    if next == marker && input.peek(1) == ch('{') {
        input.advance();
        input.advance();
    }
    input.accept(TEXT);
}

pub fn scan_template_literal_chunk(input: &mut Input, view: &View<Context>) {
    if !view.can_shift(TEXT) {
        return;
    }
    match view.context().kind {
        Kind::Quoted if input.next == ch('\\') => read_escape(input),
        Kind::Quoted | Kind::Heredoc(_) if input.next != -1 => accept_one(input, TEXT),
        _ => {}
    }
}

fn read_escape(input: &mut Input) {
    let kind = input.advance();
    let digits = if kind == ch('u') {
        4
    } else if kind == ch('U') {
        8
    } else if ['"', 'n', 'r', 't', '\\'].map(ch).contains(&kind) {
        0
    } else {
        return;
    };
    for _ in 0..digits {
        if !is_hex(input.advance()) {
            return;
        }
    }
    accept_one(input, TEXT);
}

pub fn scan_heredoc_identifier(input: &mut Input, view: &View<Context>) {
    if input.next == -1 || !view.can_shift(HEREDOC_NAME) {
        return;
    }
    if let Kind::Heredoc(name) = &view.context().kind {
        if view.can_shift(TEXT) {
            read_heredoc(input, name);
        }
        return;
    }
    while Letters::Any.has(input.next) || input.next == ch('_') || input.next == ch('-') {
        input.advance();
    }
    input.accept(HEREDOC_NAME);
}

/// Reads spaces, and the name if it is alone on a line after them.
fn read_heredoc(input: &mut Input, name: &[i32]) {
    let start = input.pos;
    let mut has_line_break = false;
    while is_space(input.next) {
        has_line_break |= input.next == NEW_LINE;
        input.advance();
    }
    if input.pos > start {
        input.accept(TEXT);
    }
    if !has_line_break {
        return;
    }
    for (index, unit) in name.iter().enumerate() {
        if input.next != *unit {
            if index > 0 {
                input.accept(TEXT);
            }
            return;
        }
        input.advance();
    }
    let mut offset = 0;
    loop {
        let after = input.peek(offset);
        if after == -1 || after == NEW_LINE {
            return input.accept(HEREDOC_NAME);
        }
        if !is_space(after) {
            return input.accept(TEXT);
        }
        offset += 1;
    }
}
