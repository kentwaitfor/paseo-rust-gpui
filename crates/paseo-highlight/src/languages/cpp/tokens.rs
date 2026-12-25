use crate::languages::characters::*;
use crate::lezer::{Input, View};

const RAW_STRING: u16 = 1;
const TEMPLATE_ARGS_END_FALLBACK: u16 = 2;
const MACRO_NAME: u16 = 3;

/// A text such as `R"x(...)x"`, which can also start with `L`, `u`, `U` or `u8`.
pub fn raw_string(input: &mut Input, _: &View<()>) {
    if input.next == ch('L') || input.next == ch('U') {
        input.advance();
    } else if input.next == ch('u') {
        input.advance();
        if input.next == ch('8') {
            input.advance();
        }
    }
    if input.next != ch('R') || input.advance() != ch('"') {
        return;
    }
    input.advance();
    let mut marker = Vec::new();
    while input.next != ch('(') {
        if input.next == SPACE || input.next <= CARRIAGE_RETURN || input.next == ch(')') {
            return;
        }
        marker.push(input.next);
        input.advance();
    }
    marker.push(ch('"'));
    input.advance();
    loop {
        if input.next < 0 {
            return input.accept(RAW_STRING);
        }
        if input.next == ch(')') && (1..).zip(&marker).all(|(at, c)| input.peek(at) == *c) {
            return input.accept_at(RAW_STRING, 1 + marker.len() as isize);
        }
        input.advance();
    }
}

pub fn fallback(input: &mut Input, _: &View<()>) {
    if input.next == ch('>') {
        // The first of two that each close a list of template arguments. Otherwise `>>` is one operator.
        if input.peek(1) == ch('>') {
            input.accept_at(TEMPLATE_ARGS_END_FALLBACK, 1);
        }
        return;
    }
    let (mut has_letter, mut count) = (false, 0);
    while is_word(input.next) {
        if is_letter(input.next) {
            if input.next >= ch('a') {
                return;
            }
            has_letter = true;
        }
        input.advance();
        count += 1;
    }
    if has_letter && count > 1 {
        input.accept(MACRO_NAME);
    }
}
