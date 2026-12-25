use crate::languages::characters::*;
use crate::languages::nesting::Nesting;
use crate::lezer::{Input, Tracker, View};

const PRINT_KEYWORD: u16 = 1;
const INDENT: u16 = 194;
const DEDENT: u16 = 195;
const NEW_LINE_TERM: u16 = 196;
const BLANK_LINE_START: u16 = 197;
const NEW_LINE_BRACKETED: u16 = 198;
const EOF: u16 = 199;
const STRING_CONTENT: u16 = 200;
const ESCAPE: u16 = 2;
const REPLACEMENT_START: u16 = 3;
const STRING_END: u16 = 201;
const PAREN_L: u16 = 24;
const BRACKET_L: u16 = 55;
const BRACE_L: u16 = 59;
const STRING: u16 = 71;
const FORMAT_STRING: u16 = 72;
/// The first of sixteen ways to start a text. The four lowest bits of the distance to it are double quotes, three
/// quotes, raw and format.
const STRING_START: u16 = 241;
/// Everything that stands in brackets, such as arguments and lists.
const BRACKETED_TERMS: [u16; 19] = [
    25, 49, 50, 263, 65, 130, 56, 57, 238, 62, 63, 72, 73, 77, 60, 61, 151, 152, 155,
];
const TYPE_PARAM_LIST: u16 = 112;

const BRACKETED: u32 = 1;
const IN_STRING: u32 = 2;
const DOUBLE_QUOTE: u32 = 4;
const LONG: u32 = 8;
const RAW: u32 = 16;
const FORMAT: u32 = 32;

/// A block, some brackets or a text.
pub struct Block {
    indent: u32,
    flags: u32,
    hash: u32,
}

pub type Context = Nesting<Block>;

fn context(parent: Option<&Context>, indent: u32, flags: u32) -> Context {
    // The original means to add the shifted number, but `<<` comes last in JavaScript.
    let around = parent.map_or(0, |parent| parent.hash.wrapping_add(parent.hash) << 8);
    let hash = around
        .wrapping_add(indent)
        .wrapping_add(indent << 4)
        .wrapping_add(flags)
        .wrapping_add(flags << 6);
    Nesting::new(
        parent,
        Block {
            indent,
            flags,
            hash,
        },
    )
}

fn string_flags(term: u16) -> Option<u32> {
    let kind = u32::from(term.checked_sub(STRING_START)?);
    let flag = |bit: u32, flag| if kind & bit == 0 { 0 } else { flag };
    (kind < 16)
        .then(|| flag(1, DOUBLE_QUOTE) | flag(2, LONG) | flag(4, RAW) | flag(8, FORMAT) | IN_STRING)
}

pub const TRACK_INDENT: Tracker<Context> = Tracker {
    start: || context(None, 0, 0),
    reduce: |around, term, _, _| {
        let ends_brackets = BRACKETED_TERMS.contains(&term) || term == TYPE_PARAM_LIST;
        let ends_string = term == STRING || term == FORMAT_STRING;
        let ends = around.flags & BRACKETED != 0 && ends_brackets
            || ends_string && around.flags & IN_STRING != 0;
        around.around().filter(|_| ends).cloned()
    },
    shift: |around, term, input, view| match term {
        INDENT => Some(context(Some(around), indent_before(input, view.pos()), 0)),
        DEDENT => around.around().cloned(),
        PAREN_L | BRACKET_L | BRACE_L | REPLACEMENT_START => {
            Some(context(Some(around), 0, BRACKETED))
        }
        _ => string_flags(term)
            .map(|flags| context(Some(around), 0, flags | around.flags & BRACKETED)),
    },
    hash: Some(|around| around.hash),
};

fn wider(depth: u32, space: i32) -> u32 {
    depth + if space == TAB { 8 - depth % 8 } else { 1 }
}

/// How far the spaces from here to `end` go.
fn indent_before(input: &mut Input, end: usize) -> u32 {
    let mut depth = 0;
    while input.pos < end && input.next >= 0 {
        depth = wider(depth, input.next);
        input.advance();
    }
    depth
}

pub fn newlines(input: &mut Input, view: &View<Context>) {
    if input.next < 0 {
        input.accept(EOF);
        return;
    }
    if view.context().flags & BRACKETED != 0 {
        if is_line_break(input.next) {
            input.accept_at(NEW_LINE_BRACKETED, 1);
        }
        return;
    }
    let before = input.peek(-1);
    if (before < 0 || is_line_break(before)) && view.can_shift(BLANK_LINE_START) {
        let mut spaces = 0;
        while input.next == SPACE || input.next == TAB {
            input.advance();
            spaces += 1;
        }
        if is_line_break(input.next) || input.next == ch('#') {
            input.accept_at(BLANK_LINE_START, -spaces);
        }
    } else if is_line_break(input.next) {
        input.accept_at(NEW_LINE_TERM, 1);
    }
}

pub fn indentation(input: &mut Input, view: &View<Context>) {
    let around = view.context();
    if around.flags != 0 || !is_line_break(input.peek(-1)) {
        return;
    }
    let mut depth = 0;
    let mut count = 0;
    while input.next == SPACE || input.next == TAB {
        depth = wider(depth, input.next);
        input.advance();
        count += 1;
    }
    if depth != around.indent && !is_line_break(input.next) && input.next != ch('#') {
        if depth < around.indent {
            input.accept_at(DEDENT, -count);
        } else {
            input.accept(INDENT);
        }
    }
}

/// The `print` of Python 2, which needs no brackets.
pub fn legacy_print(input: &mut Input, _: &View<Context>) {
    for c in "print".chars() {
        if input.next != ch(c) {
            return;
        }
        input.advance();
    }
    if is_word(input.next) {
        return;
    }
    let mut offset = 0;
    while [SPACE, TAB].contains(&input.peek(offset)) {
        offset += 1;
    }
    let next = input.peek(offset);
    if next != ch('(') && next != ch('.') && !is_line_break(next) && next != ch('#') {
        input.accept(PRINT_KEYWORD);
    }
}

pub fn strings(input: &mut Input, view: &View<Context>) {
    let has = |flag| view.context().flags & flag != 0;
    let quote = if has(DOUBLE_QUOTE) { ch('"') } else { ch('\'') };
    let (is_long, has_escapes, has_format) = (has(LONG), !has(RAW), has(FORMAT));

    let start = input.pos;
    while input.next >= 0 {
        let is_start = input.pos == start;
        if has_format && input.next == ch('{') {
            if input.peek(1) == ch('{') {
                input.advance_by(2);
                continue;
            }
            if is_start {
                input.accept_at(REPLACEMENT_START, 1);
                return;
            }
            break;
        }
        if input.next == ch('\\') && has_escapes {
            if is_start {
                let escaped = input.advance();
                if escaped >= 0 {
                    input.advance();
                    skip_escape(input, escaped);
                }
                input.accept(ESCAPE);
                return;
            }
            break;
        }
        if input.next == ch('\\') && input.peek(1) > -1 {
            // Quotes after a backslash don't end a raw text either.
            input.advance_by(2);
        } else if input.next == quote
            && (!is_long || input.peek(1) == quote && input.peek(2) == quote)
        {
            if is_start {
                input.accept_at(STRING_END, if is_long { 3 } else { 1 });
                return;
            }
            break;
        } else if input.next == NEW_LINE {
            if is_long {
                input.advance();
            } else if is_start {
                input.accept(STRING_END);
                return;
            }
            break;
        } else {
            input.advance();
        }
    }
    if input.pos > start {
        input.accept(STRING_CONTENT);
    }
}

fn skip_escape(input: &mut Input, kind: i32) {
    let mut skip = |most: usize, test: fn(i32) -> bool| {
        for _ in 0..most {
            if !test(input.next) {
                break;
            }
            input.advance();
        }
    };
    match u8::try_from(kind).unwrap_or(0) {
        b'o' => skip(2, |c| (ch('0')..=ch('7')).contains(&c)),
        b'x' => skip(2, is_hex),
        b'u' => skip(4, is_hex),
        b'U' => skip(8, is_hex),
        b'N' if input.next == ch('{') => {
            input.advance();
            while input.next >= 0 && !"}'\"\n".chars().any(|c| ch(c) == input.next) {
                input.advance();
            }
            if input.next == ch('}') {
                input.advance();
            }
        }
        _ => {}
    }
}
