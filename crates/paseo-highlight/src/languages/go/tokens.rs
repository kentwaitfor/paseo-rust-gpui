use crate::languages::characters::*;
use crate::lezer::{Input, Tracker, View};

const INSERTED_SEMI: u16 = 177;
const SPACES: u16 = 179;
/// The tokens after which a line break ends a statement: names, texts, numbers, closing brackets and more.
const ENDS_STATEMENT: [u16; 12] = [184, 12, 13, 17, 20, 25, 53, 95, 142, 144, 145, 148];

/// Whether the last token can end a statement.
pub type Context = bool;

pub const TRACK_TOKENS: Tracker<Context> = Tracker {
    start: || false,
    shift: |_, term, _, _| (term != SPACES).then(|| ENDS_STATEMENT.contains(&term)),
    reduce: |_, _, _, _| None,
    hash: Some(|_| 0),
};

pub fn semicolon(input: &mut Input, view: &View<Context>) {
    let mut scan = 0;
    let mut next = input.next;
    loop {
        let is_end =
            next < 0 || is_line_break(next) || next == ch('/') && input.peek(scan + 1) == ch('/');
        if *view.context() && is_end || next == ch(')') || next == ch('}') {
            input.accept(INSERTED_SEMI);
        }
        if next != SPACE && next != TAB {
            return;
        }
        scan += 1;
        next = input.peek(scan);
    }
}
