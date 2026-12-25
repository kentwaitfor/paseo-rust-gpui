use crate::languages::characters::*;
use crate::lezer::{Input, View};

const CLOSURE_PARAM_DELIM: u16 = 1;
const TP_OPEN: u16 = 2;
const TP_CLOSE: u16 = 3;
const RAW_STRING: u16 = 4;
const FLOAT: u16 = 5;

fn skip_digits(input: &mut Input) {
    while is_digit(input.next) || input.next == ch('_') {
        input.advance();
    }
}

pub fn literal_tokens(input: &mut Input, _: &View<()>) {
    if is_digit(input.next) {
        if is_float(input) {
            input.accept(FLOAT);
        }
    } else if (input.next == ch('b') || input.next == ch('r')) && is_raw_string(input) {
        input.accept(RAW_STRING);
    }
}

fn is_float(input: &mut Input) -> bool {
    let mut is_float = false;
    skip_digits(input);
    if input.next == ch('.') {
        is_float = true;
        input.advance();
        if is_digit(input.next) {
            skip_digits(input);
        } else if input.next == ch('.') || input.next > 0x7f || is_word(input.next) {
            return false;
        }
    }
    if input.next == ch('e') || input.next == ch('E') {
        is_float = true;
        input.advance();
        if input.next == ch('+') || input.next == ch('-') {
            input.advance();
        }
        if !is_digit(input.next) && input.next != ch('_') {
            return false;
        }
        skip_digits(input);
    }
    if input.next == ch('f') {
        let size = [input.peek(1), input.peek(2)];
        if size != [ch('3'), ch('2')] && size != [ch('6'), ch('4')] {
            return false;
        }
        input.advance_by(3);
        is_float = true;
    }
    is_float
}

fn is_raw_string(input: &mut Input) -> bool {
    if input.next == ch('b') {
        input.advance();
    }
    if input.next != ch('r') {
        return false;
    }
    input.advance();
    let mut hashes = 0;
    while input.next == ch('#') {
        hashes += 1;
        input.advance();
    }
    if input.next != ch('"') {
        return false;
    }
    input.advance();
    'content: while input.next >= 0 {
        let is_quote = input.next == ch('"');
        input.advance();
        if is_quote {
            for _ in 0..hashes {
                if input.next != ch('#') {
                    continue 'content;
                }
                input.advance();
            }
            return true;
        }
    }
    false
}

pub fn closure_param(input: &mut Input, _: &View<()>) {
    if input.next == ch('|') {
        input.accept_at(CLOSURE_PARAM_DELIM, 1);
    }
}

pub fn tp_delim(input: &mut Input, _: &View<()>) {
    if input.next == ch('<') {
        input.accept_at(TP_OPEN, 1);
    } else if input.next == ch('>') {
        input.accept_at(TP_CLOSE, 1);
    }
}
