use crate::languages::characters::*;
use crate::lezer::{Input, View};

/// The terms of a text.
struct Terms {
    content: u16,
    dollar_brace: u16,
    end: u16,
    escape: u16,
}

const SHORT: Terms = Terms {
    content: 63,
    dollar_brace: 64,
    end: 65,
    escape: 66,
};
/// Between `''`, where the spaces before each line don't count.
const INDENTED: Terms = Terms {
    content: 67,
    dollar_brace: 68,
    end: 69,
    escape: 70,
};

pub fn scan_string(input: &mut Input, _: &View<()>) {
    read_text(input, &SHORT, false);
}

pub fn scan_ind_string(input: &mut Input, _: &View<()>) {
    read_text(input, &INDENTED, true);
}

fn read_text(input: &mut Input, terms: &Terms, is_indented: bool) {
    let mut before = -1;
    for count in 0.. {
        let next = input.next;
        if next < 0 {
            if count > 0 {
                input.accept(terms.content);
            }
            return;
        }
        if !is_indented && next == ch('"') {
            if count > 0 {
                input.accept(terms.content);
            } else {
                input.accept_at(terms.end, 1);
            }
            return;
        }
        if is_indented && next == ch('\'') && before == next {
            if count > 1 {
                input.accept_at(terms.content, -1);
            } else {
                input.accept_at(terms.end, 1);
            }
            return;
        }
        if next == ch('{') && before == ch('$') {
            if count == 1 {
                input.accept_at(terms.dollar_brace, 1);
            } else {
                input.accept_at(terms.content, -1);
            }
            return;
        }
        if next == ch('\\') {
            // The original goes on after this, so the text can still become longer.
            input.advance();
            input.accept_at(terms.escape, 1);
        }
        before = next;
        input.advance();
    }
}
