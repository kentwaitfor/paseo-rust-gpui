use crate::languages::characters::*;
use crate::lezer::{Input, Tracker, View};

const NO_SEMI: u16 = 316;
const NO_SEMI_TYPE: u16 = 317;
const INC_DEC: u16 = 1;
const INC_DEC_PREFIX: u16 = 2;
const QUESTION_DOT: u16 = 3;
const JSX_START_TAG: u16 = 4;
const INSERT_SEMI: u16 = 318;
const SPACES: u16 = 320;
const NEW_LINE_TERM: u16 = 321;
const LINE_COMMENT: u16 = 5;
const BLOCK_COMMENT: u16 = 6;
const JSX_DIALECT: usize = 0;

/// Whether a line break came before, which can end a statement.
pub type Context = bool;

pub const TRACK_NEWLINE: Tracker<Context> = Tracker {
    start: || false,
    shift: |_, term, _, _| {
        let keeps = matches!(term, LINE_COMMENT | BLOCK_COMMENT | SPACES);
        (!keeps).then_some(term == NEW_LINE_TERM)
    },
    reduce: |_, _, _, _| None,
    hash: None,
};

pub fn insert_semicolon(input: &mut Input, view: &View<Context>) {
    if input.next == ch('}') || input.next == -1 || *view.context() {
        input.accept(INSERT_SEMI);
    }
}

pub fn no_semicolon(input: &mut Input, view: &View<Context>) {
    let next = input.next;
    if is_any_space(next) {
        return;
    }
    if next == ch('/') && [ch('/'), ch('*')].contains(&input.peek(1)) {
        return;
    }
    if next != ch('}') && next != ch(';') && next != -1 && !view.context() {
        input.accept(NO_SEMI);
    }
}

pub fn no_semicolon_type(input: &mut Input, view: &View<Context>) {
    if input.next == ch('[') && !view.context() {
        input.accept(NO_SEMI_TYPE);
    }
}

pub fn operator_token(input: &mut Input, view: &View<Context>) {
    let next = input.next;
    if next == ch('+') || next == ch('-') {
        if next == input.advance() {
            input.advance();
            let is_postfix = !view.context() && view.can_shift(INC_DEC);
            input.accept(if is_postfix { INC_DEC } else { INC_DEC_PREFIX });
        }
    } else if next == ch('?') && input.peek(1) == ch('.') {
        input.advance();
        input.advance();
        if !is_digit(input.next) {
            input.accept(QUESTION_DOT);
        }
    }
}

fn is_name_start(c: i32) -> bool {
    is_letter(c) || c == ch('_') || c >= 192
}

fn is_name(c: i32) -> bool {
    is_name_start(c) || is_digit(c)
}

/// Finds the start of a JSX tag, unless a name and a comma or `extends` follow, as in type parameters.
pub fn jsx(input: &mut Input, view: &View<Context>) {
    if input.next != ch('<') || !view.has_dialect(JSX_DIALECT) {
        return;
    }
    input.advance();
    if input.next == ch('/') {
        return;
    }
    let mut back = 0;
    let mut skip = |input: &mut Input, test: fn(i32) -> bool| {
        while test(input.next) {
            input.advance();
            back += 1;
        }
    };
    skip(input, is_any_space);
    if is_name_start(input.next) {
        skip(input, is_name);
        skip(input, is_any_space);
        if input.next == ch(',') {
            return;
        }
        let mut is_extends = true;
        for c in "extends".chars() {
            if input.next != ch(c) {
                is_extends = false;
                break;
            }
            input.advance();
            back += 1;
        }
        if is_extends && !is_name_start(input.next) {
            return;
        }
    }
    input.accept_at(JSX_START_TAG, -back);
}
