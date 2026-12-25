use crate::languages::characters::*;
use crate::languages::letters::Letters;
use crate::lezer::{Input, View};

const NOT_IN: u16 = 189;
const DOUBLE_SLASH: u16 = 190;
const DOC_AT: u16 = 191;
const BEFORE_UNARY_OP: u16 = 192;
const NEWLINE_TERMINATOR: u16 = 193;
const NEWLINE_BEFORE_BINARY_OPERATOR: u16 = 194;
const NEWLINE_BEFORE_DO: u16 = 195;
const IMMEDIATE_PAREN_OPEN: u16 = 1;
const IMMEDIATE_SQUARE_OPEN: u16 = 2;
const IMMEDIATE_COLON_WHITESPACE: u16 = 196;
const ATOM_WORD: u16 = 197;
const KEYWORD_WORD: u16 = 198;
const SIGIL_MODIFIERS: u16 = 23;
const IDENTIFIER: u16 = 199;
const UNDERSCORED_IDENTIFIER: u16 = 200;

fn is_inline_space(c: i32) -> bool {
    matches!(c, SPACE | TAB)
}

fn is_blank(c: i32) -> bool {
    is_inline_space(c) || is_line_break(c)
}

/// Whether a word cannot go on with this.
fn ends_word(c: i32) -> bool {
    let is_sign = |c| "@.+-^*/<>|~=&\\%{}[]()\"',;#".contains(c);
    c == -1 || is_blank(c) || u8::try_from(c).is_ok_and(|c| is_sign(char::from(c)))
}

/// Whether the text is `offset` units from here.
fn sees(input: &mut Input, offset: isize, text: &str) -> bool {
    (offset..)
        .zip(text.chars())
        .all(|(offset, c)| input.peek(offset) == ch(c))
}

/// The end of the blanks that start `offset` units from here.
fn skip(input: &mut Input, mut offset: isize, is_skipped: fn(i32) -> bool) -> isize {
    while is_skipped(input.peek(offset)) {
        offset += 1;
    }
    offset
}

/// The next code point, and how many units it has.
fn code_point(input: &mut Input) -> (i32, usize) {
    let next = input.next;
    if (0xd800..=0xdbff).contains(&next) {
        let second = input.peek(1);
        if (0xdc00..=0xdfff).contains(&second) {
            return (0x10000 + ((next - 0xd800) << 10) + (second - 0xdc00), 2);
        }
    }
    (next, 1)
}

/// A text in quotes or brackets.
struct Quoted {
    term: u16,
    has_values: bool,
    end: i32,
    /// How often the end is repeated. Three times is a heredoc.
    count: isize,
}

const fn quoted(term: u16, has_values: bool, end: char, count: isize) -> Quoted {
    Quoted {
        term,
        has_values,
        end: ch(end),
        count,
    }
}

const QUOTED: [Quoted; 20] = [
    quoted(4, true, '\'', 1),
    quoted(3, true, '"', 1),
    quoted(6, true, '\'', 3),
    quoted(5, true, '"', 3),
    quoted(7, true, ')', 1),
    quoted(8, true, '}', 1),
    quoted(9, true, ']', 1),
    quoted(10, true, '>', 1),
    quoted(11, true, '|', 1),
    quoted(12, true, '/', 1),
    quoted(14, false, '\'', 1),
    quoted(13, false, '"', 1),
    quoted(16, false, '\'', 3),
    quoted(15, false, '"', 3),
    quoted(17, false, ')', 1),
    quoted(18, false, '}', 1),
    quoted(19, false, ']', 1),
    quoted(20, false, '>', 1),
    quoted(21, false, '|', 1),
    quoted(22, false, '/', 1),
];

pub fn quoted_content_tokens(input: &mut Input, view: &View<()>) {
    let quoted = QUOTED.iter().find(|quoted| view.can_shift(quoted.term));
    if let Some(quoted) = quoted.filter(|quoted| read_quoted(input, quoted)) {
        input.accept(quoted.term);
    }
}

/// Goes to the end of the text, a value or an escape. Returns whether there is anything before it.
fn read_quoted(input: &mut Input, quoted: &Quoted) -> bool {
    let is_heredoc = quoted.count == 3;
    let mut has_content = false;
    loop {
        let is_new_line = is_line_break(input.next);
        if is_new_line {
            has_content = true;
            while is_blank(input.advance()) {}
        }
        if input.next == quoted.end {
            let is_same = |offset: &isize| input.peek(*offset) == quoted.end;
            let count = 1 + (1..quoted.count).take_while(is_same).count();
            if count as isize == quoted.count && (!is_heredoc || is_new_line) {
                return has_content;
            }
            input.advance_by(count);
        } else {
            let after = input.peek(1);
            let is_end = match input.next {
                -1 => true,
                HASH => quoted.has_values && after == ch('{'),
                BACKSLASH => {
                    let is_joined = is_heredoc && after == NEW_LINE;
                    !is_joined && (quoted.has_values || after == quoted.end)
                }
                _ => false,
            };
            if is_end {
                return has_content;
            }
            input.advance();
        }
        has_content = true;
    }
}

const HASH: i32 = ch('#');
const BACKSLASH: i32 = ch('\\');

pub fn sigil_tokens(input: &mut Input, _: &View<()>) {
    if is_letter(input.next) || is_digit(input.next) {
        while is_letter(input.next) || is_digit(input.next) {
            input.advance();
        }
        input.accept(SIGIL_MODIFIERS);
    }
}

pub fn immediate_tokens(input: &mut Input, view: &View<()>) {
    if is_blank(input.peek(-1)) {
        return;
    }
    let next = input.next;
    if next == ch('(') && view.can_shift(IMMEDIATE_PAREN_OPEN) {
        input.advance();
        input.accept(IMMEDIATE_PAREN_OPEN);
    } else if next == ch('[') && view.can_shift(IMMEDIATE_SQUARE_OPEN) {
        input.advance();
        input.accept(IMMEDIATE_SQUARE_OPEN);
    } else if next == ch(':')
        && view.can_shift(IMMEDIATE_COLON_WHITESPACE)
        && is_blank(input.advance())
    {
        input.accept(IMMEDIATE_COLON_WHITESPACE);
    }
}

pub fn before_unary_op_token(input: &mut Input, _: &View<()>) {
    if !is_inline_space(input.next) {
        return;
    }
    while is_inline_space(input.advance()) {}
    let after = input.peek(1);
    let is_other_operator = if input.next == ch('+') {
        after == ch('+')
    } else if input.next == ch('-') {
        after == ch('-') || after == ch('>')
    } else {
        return;
    };
    if !is_other_operator && after != ch(':') && after != ch('/') && !is_blank(after) {
        input.accept(BEFORE_UNARY_OP);
    }
}

/// Reads a word that can end with `?` or `!`. Returns whether there is one.
fn read_word(input: &mut Input, start: Letters, also: char) -> bool {
    let (mut code, mut length) = code_point(input);
    if !start.has(code) && code != ch('_') {
        return false;
    }
    loop {
        input.advance_by(length);
        (code, length) = code_point(input);
        if !Letters::Continue.has(code) && code != ch(also) {
            break;
        }
    }
    if input.next == ch('?') || input.next == ch('!') {
        input.advance();
    }
    true
}

pub fn atom_word_token(input: &mut Input, _: &View<()>) {
    if input.next == ch(':') {
        input.advance();
        if read_word(input, Letters::Start, '@') {
            input.accept(ATOM_WORD);
        }
    }
}

pub fn keyword_word_token(input: &mut Input, _: &View<()>) {
    let is_word = read_word(input, Letters::Start, '@');
    if is_word && input.next == ch(':') && is_blank(input.advance()) {
        input.accept(KEYWORD_WORD);
    }
}

pub fn identifier_token(input: &mut Input, _: &View<()>) {
    let is_underscored = input.next == ch('_');
    let is_name = read_word(input, Letters::SmallStart, '_');
    if is_name {
        input.accept(if is_underscored {
            UNDERSCORED_IDENTIFIER
        } else {
            IDENTIFIER
        });
    } else if sees(input, 0, "...") && ends_word(input.peek(3)) {
        input.accept_at(IDENTIFIER, 3);
    }
}

pub fn not_in_token(input: &mut Input, _: &View<()>) {
    if let Some(length) = not_in(input, 0) {
        input.accept_at(NOT_IN, length);
    }
}

/// The end of `not in`, if it is `offset` units from here.
fn not_in(input: &mut Input, offset: isize) -> Option<isize> {
    if !sees(input, offset, "not") {
        return None;
    }
    let offset = skip(input, offset + 3, is_inline_space);
    (sees(input, offset, "in") && ends_word(input.peek(offset + 2))).then_some(offset + 2)
}

pub fn double_slash_token(input: &mut Input, _: &View<()>) {
    if sees(input, 0, "//") {
        input.accept_at(DOUBLE_SLASH, 2);
    }
}

pub fn at_token(input: &mut Input, _: &View<()>) {
    // Only a few names have documentation after them.
    let mut is_doc = |name: &str| sees(input, 0, name) && is_blank(input.peek(name.len() as isize));
    if ["@doc", "@moduledoc", "@typedoc"]
        .into_iter()
        .any(&mut is_doc)
    {
        input.accept_at(DOC_AT, 1);
    }
}

pub fn newline_tokens(input: &mut Input, view: &View<()>) {
    if input.next == CARRIAGE_RETURN {
        input.advance();
    }
    if input.next != NEW_LINE {
        return;
    }
    input.advance();
    let mut offset = 0;
    let mut has_line_break = false;
    while is_blank(input.peek(offset)) {
        has_line_break |= is_line_break(input.peek(offset));
        offset += 1;
    }
    if view.can_shift(NEWLINE_BEFORE_DO)
        && sees(input, offset, "do")
        && ends_word(input.peek(offset + 2))
    {
        return input.accept(NEWLINE_BEFORE_DO);
    }
    if view.can_shift(NEWLINE_BEFORE_BINARY_OPERATOR) && is_operator(input, offset) {
        return input.accept(NEWLINE_BEFORE_BINARY_OPERATOR);
    }
    // A semicolon ends the line itself, and after a comment or an empty line comes another line break.
    let after = input.peek(offset);
    let is_end = after != ch(';') && after != ch('#') && !has_line_break;
    if is_end && view.can_shift(NEWLINE_TERMINATOR) {
        input.accept(NEWLINE_TERMINATOR);
    }
}

/// Operators between two values, and other signs that start like one. The first that fits counts. `&&&`, `===`,
/// `=~` and `=>` are not here, because the original stops before their last character.
const OPERATORS: [(&str, bool); 46] = [
    ("&&", true),
    ("==", true),
    ("=", true),
    (":::", false),
    ("::", true),
    ("+++", true),
    ("++", true),
    ("---", true),
    ("--", true),
    ("->", true),
    ("<=", true),
    ("<-", true),
    ("<>", true),
    ("<~>", true),
    ("<~", true),
    ("<|>", true),
    ("<|", false),
    ("<<<", true),
    ("<<~", true),
    ("<<", false),
    ("<", true),
    (">=", true),
    (">>>", true),
    (">>", false),
    (">", true),
    ("^^^", true),
    ("!==", true),
    ("!=", true),
    ("~>>", true),
    ("~>", true),
    ("|||", true),
    ("||", true),
    ("|>", true),
    ("|", true),
    ("**", true),
    ("*", true),
    ("//", true),
    ("/", true),
    ("...", false),
    ("..", true),
    (".", true),
    ("\\\\", true),
    ("when", true),
    ("and", true),
    ("or", true),
    ("in", true),
];

fn is_operator(input: &mut Input, offset: isize) -> bool {
    if let Some(end) = not_in(input, offset) {
        return ends_operator(input, end);
    }
    let found = OPERATORS
        .iter()
        .find(|(operator, _)| sees(input, offset, operator));
    let Some((operator, true)) = found else {
        return false;
    };
    let end = offset + operator.len() as isize;
    let is_word = operator.starts_with(|c: char| c.is_ascii_lowercase());
    (!is_word || ends_word(input.peek(end))) && ends_operator(input, end)
}

/// Whether this comes after an operator that is not a keyword, as in `+: 1`, or a name, as in `+/2`.
fn ends_operator(input: &mut Input, offset: isize) -> bool {
    if input.peek(offset) == ch(':') {
        return !is_blank(input.peek(offset + 1));
    }
    let offset = skip(input, offset, is_inline_space);
    if input.peek(offset) != ch('/') {
        return true;
    }
    let offset = skip(input, offset + 1, is_blank);
    !is_digit(input.peek(offset))
}
