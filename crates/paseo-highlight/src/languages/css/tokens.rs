use crate::languages::characters::*;
use crate::lezer::{Input, View};

const DESCENDANT_OP: u16 = 122;
const UNIT: u16 = 1;
const IDENTIFIER: u16 = 123;
const CALLEE: u16 = 124;
const VARIABLE_NAME: u16 = 2;
const QUERY_IDENTIFIER: u16 = 125;
const QUERY_VARIABLE_NAME: u16 = 3;
const QUERY_CALLEE: u16 = 4;

fn is_alpha(c: i32) -> bool {
    is_letter(c) || c >= 161
}

pub fn identifiers(input: &mut Input, view: &View<()>) {
    name(input, view, IDENTIFIER, VARIABLE_NAME, CALLEE);
}

pub fn query_identifiers(input: &mut Input, view: &View<()>) {
    name(
        input,
        view,
        QUERY_IDENTIFIER,
        QUERY_VARIABLE_NAME,
        QUERY_CALLEE,
    );
}

fn name(input: &mut Input, view: &View<()>, identifier: u16, variable: u16, callee: u16) {
    let mut is_inside = false;
    let mut dashes = 0;
    for index in 0.. {
        let next = input.next;
        if is_alpha(next) || next == ch('-') || next == ch('_') || is_inside && is_digit(next) {
            is_inside |= next != ch('-') || index > 0;
            if dashes == index && next == ch('-') {
                dashes += 1;
            }
            input.advance();
        } else if next == ch('\\') && input.peek(1) != NEW_LINE {
            input.advance();
            if is_hex(input.next) {
                while is_hex(input.advance()) {}
                if input.next == SPACE {
                    input.advance();
                }
            } else if input.next > -1 {
                input.advance();
            }
            is_inside = true;
        } else {
            if is_inside {
                let is_variable = dashes == 2 && view.can_shift(VARIABLE_NAME);
                input.accept(match next {
                    _ if is_variable => variable,
                    _ if next == ch('(') => callee,
                    _ => identifier,
                });
            }
            return;
        }
    }
}

pub fn descendant(input: &mut Input, _: &View<()>) {
    if is_any_space(input.peek(-1)) {
        let next = input.next;
        let starts = is_alpha(next)
            || "_#.*[-&".chars().any(|c| ch(c) == next)
            || next == ch(':') && is_alpha(input.peek(1));
        if starts {
            input.accept(DESCENDANT_OP);
        }
    }
}

pub fn unit_token(input: &mut Input, _: &View<()>) {
    if is_any_space(input.peek(-1)) {
        return;
    }
    // A letter right after `%` belongs to the unit in the original too, because it looks at `%` again.
    let next = input.next;
    if next == ch('%') {
        input.advance();
        input.accept(UNIT);
    }
    if is_alpha(next) {
        loop {
            let next = input.advance();
            if !is_alpha(next) && !is_digit(next) {
                break;
            }
        }
        input.accept(UNIT);
    }
}
