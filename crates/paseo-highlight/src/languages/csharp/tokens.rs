use crate::languages::characters::*;
use crate::lezer::{Input, View};

/// The terms of a text with values in it.
struct Terms {
    content: u16,
    brace: u16,
    end: u16,
}

const REGULAR: Terms = Terms {
    content: 296,
    brace: 297,
    end: 298,
};
const VERBATIM: Terms = Terms {
    content: 299,
    brace: 300,
    end: 301,
};

pub fn interp_string(input: &mut Input, _: &View<()>) {
    read_text(input, &REGULAR, false);
}

pub fn interp_vstring(input: &mut Input, _: &View<()>) {
    read_text(input, &VERBATIM, true);
}

/// In a verbatim text a backslash has no meaning, and two quotes stand for one.
fn read_text(input: &mut Input, terms: &Terms, is_verbatim: bool) {
    let mut has_content = false;
    loop {
        let next = input.next;
        let is_double = |input: &mut Input| input.peek(1) == next;
        if next == -1 {
            if has_content {
                input.accept(terms.content);
            }
            return;
        } else if next == ch('"') {
            if is_verbatim && is_double(input) {
                input.accept_at(terms.content, 2);
            } else if has_content {
                input.accept(terms.content);
            } else {
                input.accept_at(terms.end, 1);
            }
            return;
        } else if next == ch('{') {
            if is_double(input) {
                input.accept_at(terms.content, 2);
            } else {
                input.accept(terms.brace);
            }
            return;
        } else if next == ch('}') {
            if is_double(input) {
                input.accept_at(terms.content, 2);
            }
            return;
        } else if next == ch('\\') && !is_verbatim {
            if matches!(input.peek(1), BRACE_L | BRACE_R) {
                return;
            }
            input.advance();
        }
        input.advance();
        has_content = true;
    }
}

const BRACE_L: i32 = ch('{');
const BRACE_R: i32 = ch('}');
