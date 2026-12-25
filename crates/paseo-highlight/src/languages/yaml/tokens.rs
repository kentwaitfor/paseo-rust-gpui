use crate::languages::characters::*;
use crate::languages::nesting::Nesting;
use crate::lezer::{Input, Tracker, View};

const BLOCK_END: u16 = 63;
const EOF: u16 = 64;
const DIRECTIVE_END: u16 = 1;
const DOC_END: u16 = 2;
const SEQUENCE_START_MARK: u16 = 3;
const SEQUENCE_CONTINUE_MARK: u16 = 4;
const EXPLICIT_MAP_START_MARK: u16 = 5;
const EXPLICIT_MAP_CONTINUE_MARK: u16 = 6;
const FLOW_MAP_MARK: u16 = 7;
const MAP_START_MARK: u16 = 65;
const MAP_CONTINUE_MARK: u16 = 66;
const LITERAL: u16 = 8;
const QUOTED_LITERAL: u16 = 9;
const ANCHOR: u16 = 10;
const ALIAS: u16 = 11;
const TAG: u16 = 12;
const BLOCK_LITERAL_CONTENT: u16 = 13;
const BRACKET_L: u16 = 19;
const FLOW_SEQUENCE: u16 = 20;
const COLON: u16 = 29;
const BRACE_L: u16 = 33;
const FLOW_MAPPING: u16 = 34;
const BLOCK_LITERAL_HEADER: u16 = 47;

/// How far a key may be from its colon.
const LONGEST_KEY: usize = 1024;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    Top,
    Sequence,
    Map,
    /// Inside of `[]` or `{}`.
    Flow,
    /// A text in a block that says how far it is indented.
    Literal,
}

/// A block, some brackets or a text.
pub struct Block {
    depth: i32,
    kind: Kind,
    hash: i32,
}

pub type Context = Nesting<Block>;

fn block(parent: Option<&Context>, depth: i32, kind: Kind) -> Context {
    // The original means to add the shifted number, but `<<` comes last in JavaScript.
    let around = parent.map_or(0, |parent| parent.hash.wrapping_add(parent.hash) << 8);
    let hash = around
        .wrapping_add(depth)
        .wrapping_add(depth << 4)
        .wrapping_add(kind as i32);
    Nesting::new(parent, Block { depth, kind, hash })
}

pub const INDENTATION: Tracker<Context> = Tracker {
    start: || block(None, -1, Kind::Top),
    reduce: |around, term, _, _| {
        let ends = around.kind == Kind::Flow && [FLOW_SEQUENCE, FLOW_MAPPING].contains(&term);
        around.around().filter(|_| ends).cloned()
    },
    shift: |around, term, input, view| {
        let start = input.pos;
        match term {
            SEQUENCE_START_MARK => Some(block(Some(around), column(input, start), Kind::Sequence)),
            MAP_START_MARK | EXPLICIT_MAP_START_MARK => {
                Some(block(Some(around), column(input, start), Kind::Map))
            }
            BLOCK_END => around.around().cloned(),
            BRACKET_L | BRACE_L => Some(block(Some(around), 0, Kind::Flow)),
            BLOCK_LITERAL_CONTENT if around.kind == Kind::Literal => around.around().cloned(),
            BLOCK_LITERAL_HEADER => {
                let header = input.read(start, view.pos());
                let indent = header
                    .chars()
                    .filter_map(|c| c.to_digit(10))
                    .find(|digit| *digit > 0)?;
                Some(block(
                    Some(around),
                    around.depth + indent as i32,
                    Kind::Literal,
                ))
            }
            _ => None,
        }
    },
    hash: Some(|around| around.hash as u32),
};

/// How far a place that was already read is from the start of its line.
fn column(input: &mut Input, pos: usize) -> i32 {
    let before = pos as isize - input.pos as isize - 1;
    let mut column = 0;
    loop {
        let c = input.peek(before - column as isize);
        if is_line_break(c) || c == -1 {
            return column;
        }
        column += 1;
    }
}

fn is_blank(c: i32) -> bool {
    c == SPACE || c == TAB
}

fn is_space(c: i32) -> bool {
    is_blank(c) || is_line_break(c)
}

fn is_separator(c: i32) -> bool {
    c < 0 || is_space(c)
}

/// Whether the line is `---` or `...`.
fn three(input: &mut Input, c: char, offset: isize) -> bool {
    (0..3).all(|at| input.peek(offset + at) == ch(c)) && is_separator(input.peek(offset + 3))
}

pub fn newlines(input: &mut Input, view: &View<Context>) {
    if input.next == -1 && view.can_shift(EOF) {
        return input.accept(EOF);
    }
    let before = input.peek(-1);
    let around = view.context();
    if !(is_line_break(before) || before < 0) || around.kind == Kind::Flow {
        return;
    }
    for (mark, term) in [('-', DIRECTIVE_END), ('.', DOC_END)] {
        if three(input, mark, 0) {
            if !view.can_shift(BLOCK_END) {
                return input.accept_at(term, 3);
            }
            input.accept(BLOCK_END);
        }
    }
    let mut depth = 0;
    while input.next == SPACE {
        depth += 1;
        input.advance();
    }
    let ends = depth < around.depth
        || depth == around.depth
            && around.kind == Kind::Sequence
            && (input.next != ch('-') || !is_separator(input.peek(1)));
    if ends && input.next != -1 && !is_line_break(input.next) && input.next != ch('#') {
        input.accept_at(BLOCK_END, -depth as isize);
    }
}

pub fn block_mark(input: &mut Input, view: &View<Context>) {
    let around = view.context();
    if around.kind == Kind::Flow {
        if input.next == ch('?') && is_separator(input.advance()) {
            input.accept(FLOW_MAP_MARK);
        }
        return;
    }
    let start = input.pos;
    let mark = |input: &mut Input, kind, more, first| {
        if around.kind == kind && around.depth == column(input, start) {
            more
        } else {
            first
        }
    };
    if input.next == ch('-') {
        if is_separator(input.advance()) {
            let term = mark(
                input,
                Kind::Sequence,
                SEQUENCE_CONTINUE_MARK,
                SEQUENCE_START_MARK,
            );
            input.accept(term);
        }
    } else if input.next == ch('?') {
        if is_separator(input.advance()) {
            let term = mark(
                input,
                Kind::Map,
                EXPLICIT_MAP_CONTINUE_MARK,
                EXPLICIT_MAP_START_MARK,
            );
            input.accept(term);
        }
    } else if skip_key(input) {
        while is_blank(input.next) {
            input.advance();
        }
        let is_known = input.pos == start && view.can_shift(COLON);
        if input.next == ch(':') && !is_known && is_separator(input.peek(1)) {
            let term = mark(input, Kind::Map, MAP_CONTINUE_MARK, MAP_START_MARK);
            input.accept_to(term, start);
        }
    }
}

/// Goes over what could be a key. False if it can't be one.
fn skip_key(input: &mut Input) -> bool {
    let start = input.pos;
    loop {
        match u8::try_from(input.next).unwrap_or(0) {
            b' ' | b'\t' => {
                if input.pos == start {
                    return false;
                }
                input.advance();
            }
            b'!' => read_tag(input),
            b'&' => read_anchor(input),
            b'*' => {
                read_anchor(input);
                return true;
            }
            b'\'' | b'"' => return read_quoted(input, true),
            b'[' | b'{' => return scan_brackets(input),
            _ => {
                read_plain(input, true, false, 0);
                return true;
            }
        }
    }
}

fn is_uri(c: i32) -> bool {
    c > SPACE && c < 127 && !"\"%,<>\\^`{|}".chars().any(|other| ch(other) == c)
}

fn read_uri_character(input: &mut Input, is_quoted: bool) -> bool {
    if input.next == ch('%') {
        input.advance();
        for _ in 0..2 {
            if is_hex(input.next) {
                input.advance();
            }
        }
        return true;
    }
    let is_uri = is_uri(input.next) || is_quoted && input.next == ch(',');
    if is_uri {
        input.advance();
    }
    is_uri
}

fn read_tag(input: &mut Input) {
    if input.advance() == ch('<') {
        input.advance();
        while read_uri_character(input, true) {}
        if input.next == ch('>') {
            input.advance();
        }
    } else {
        while read_uri_character(input, false) {}
    }
}

fn read_anchor(input: &mut Input) {
    input.advance();
    while !is_separator(input.next) && class(input.next) != Class::Flow {
        input.advance();
    }
}

/// Goes over a text in quotes. False if it can't be a key.
fn read_quoted(input: &mut Input, is_key: bool) -> bool {
    let (quote, start) = (input.next, input.pos);
    let mut has_line_break = false;
    input.advance();
    while input.next >= 0 {
        let c = input.next;
        input.advance();
        if c == quote {
            if c != ch('\'') || input.next != ch('\'') {
                break;
            }
            input.advance();
        } else if c == ch('\\') && quote == ch('"') {
            if input.next >= 0 {
                input.advance();
            }
        } else if is_line_break(c) {
            if is_key {
                return false;
            }
            has_line_break = true;
        } else if is_key && input.pos >= start + LONGEST_KEY {
            return false;
        }
    }
    !has_line_break
}

fn scan_brackets(input: &mut Input) -> bool {
    let mut open = Vec::new();
    let end = input.pos + LONGEST_KEY;
    loop {
        let next = input.next;
        if next == ch('[') || next == ch('{') {
            open.push(next);
            input.advance();
        } else if next == ch('\'') || next == ch('"') {
            if !read_quoted(input, true) {
                return false;
            }
        } else if next == ch(']') || next == ch('}') {
            // A closing bracket comes two characters after the opening one.
            if open.pop() != Some(next - 2) {
                return false;
            }
            input.advance();
            if open.is_empty() {
                return true;
            }
        } else if next < 0 || input.pos > end || is_line_break(next) {
            return false;
        } else {
            input.advance();
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Class {
    /// A space, a control character or the end.
    None,
    Safe,
    /// It means something at the start of a text.
    Indicator,
    /// The same, but it also ends a text in `[]` or `{}`.
    Flow,
}

fn class(c: i32) -> Class {
    match u8::try_from(c).unwrap_or(if c < 0 { 0 } else { 255 }) {
        0..33 => Class::None,
        b',' | b'[' | b']' | b'{' | b'}' => Class::Flow,
        b'!' | b'"' | b'#' | b'%' | b'&' | b'\'' | b'*' | b'-' | b':' | b'>' | b'?' | b'@'
        | b'`' | b'|' => Class::Indicator,
        _ => Class::Safe,
    }
}

fn is_safe(c: i32, is_in_flow: bool) -> bool {
    match class(c) {
        Class::None => false,
        Class::Flow => !is_in_flow,
        Class::Safe | Class::Indicator => true,
    }
}

/// Goes over a text without quotes. False if there is none, or if it can't be a key.
fn read_plain(input: &mut Input, is_key: bool, is_in_flow: bool, indent: i32) -> bool {
    let is_mark = [ch('?'), ch(':'), ch('-')].contains(&input.next);
    if class(input.next) != Class::Safe && !(is_mark && is_safe(input.peek(1), is_in_flow)) {
        return false;
    }
    input.advance();
    let start = input.pos;
    loop {
        let (mut next, mut offset, mut line_indent) = (input.next, 0, indent + 1);
        while is_space(next) {
            if is_line_break(next) {
                if is_key {
                    return false;
                }
                line_indent = 0;
            } else {
                line_indent += 1;
            }
            offset += 1;
            next = input.peek(offset);
        }
        let goes_on = next >= 0
            && if next == ch(':') {
                is_safe(input.peek(offset + 1), is_in_flow)
            } else if next == ch('#') {
                input.peek(offset - 1) != SPACE
            } else {
                is_safe(next, is_in_flow)
            };
        let is_outside = !is_in_flow
            && (line_indent <= indent
                || line_indent == 0 && (three(input, '-', offset) || three(input, '.', offset)));
        if !goes_on || is_outside {
            return true;
        }
        if is_key && class(next) == Class::Flow {
            return false;
        }
        input.advance_by(offset as usize + 1);
        if is_key && input.pos > start + LONGEST_KEY {
            return false;
        }
    }
}

pub fn literals(input: &mut Input, view: &View<Context>) {
    let around = view.context();
    if input.next == ch('!') {
        read_tag(input);
        input.accept(TAG);
    } else if input.next == ch('&') || input.next == ch('*') {
        let term = if input.next == ch('&') { ANCHOR } else { ALIAS };
        read_anchor(input);
        input.accept(term);
    } else if input.next == ch('\'') || input.next == ch('"') {
        read_quoted(input, false);
        input.accept(QUOTED_LITERAL);
    } else if read_plain(input, false, around.kind == Kind::Flow, around.depth) {
        input.accept(LITERAL);
    }
}

pub fn block_literal(input: &mut Input, view: &View<Context>) {
    let around = view.context();
    let mut indent = (around.kind == Kind::Literal).then_some(around.depth);
    let mut end = input.pos;
    'lines: loop {
        let mut depth = 0;
        while input.peek(depth) == SPACE {
            depth += 1;
        }
        if depth == 0 && (three(input, '-', 0) || three(input, '.', 0)) {
            break;
        }
        if !is_line_break(input.peek(depth)) {
            let depth = depth as i32;
            if depth < *indent.get_or_insert((around.depth + 1).max(depth)) {
                break;
            }
        }
        loop {
            if input.next < 0 {
                break 'lines;
            }
            let is_end = is_line_break(input.next);
            input.advance();
            if is_end {
                continue 'lines;
            }
            end = input.pos;
        }
    }
    input.accept_to(BLOCK_LITERAL_CONTENT, end);
}
