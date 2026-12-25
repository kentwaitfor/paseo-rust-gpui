use crate::languages::characters::*;
use crate::lezer::{Input, View};

const CAST_OPEN: u16 = 1;
const HEREDOC_STRING: u16 = 2;
const INTERPOLATED_STRING_CONTENT: u16 = 275;
const ESCAPE_SEQUENCE: u16 = 3;
const AFTER_INTERPOLATION: u16 = 276;
const AUTOMATIC_SEMICOLON: u16 = 277;
const EOF: u16 = 278;

const FIRST_KEYWORD: u16 = 4;
/// The keywords in the order of their terms. Some share one.
const KEYWORDS: [&[&str]; 63] = [
    &["abstract"],
    &["and"],
    &["array"],
    &["as"],
    &["true", "false"],
    &["break"],
    &["case"],
    &["catch"],
    &["clone"],
    &["const"],
    &["continue"],
    &["default"],
    &["declare"],
    &["do"],
    &["echo"],
    &["else"],
    &["elseif"],
    &["enddeclare"],
    &["endfor"],
    &["endforeach"],
    &["endif"],
    &["endswitch"],
    &["endwhile"],
    &["enum"],
    &["extends"],
    &["final"],
    &["finally"],
    &["fn"],
    &["for"],
    &["foreach"],
    &["from"],
    &["function"],
    &["global"],
    &["goto"],
    &["if"],
    &["implements"],
    &["include"],
    &["include_once"],
    &["instanceof"],
    &["insteadof"],
    &["interface"],
    &["list"],
    &["match"],
    &["namespace"],
    &["new"],
    &["null"],
    &["or"],
    &["print"],
    &["readonly"],
    &["require"],
    &["require_once"],
    &["return"],
    &["switch"],
    &["throw"],
    &["trait"],
    &["try"],
    &["unset"],
    &["use"],
    &["var"],
    &["public", "private", "protected"],
    &["while"],
    &["xor"],
    &["yield"],
];
const CAST_TYPES: [&str; 11] = [
    "int", "integer", "bool", "boolean", "float", "double", "real", "string", "array", "object",
    "unset",
];

pub fn keywords(name: &str, _: &View<()>) -> Option<u16> {
    // As in JavaScript, where the Kelvin sign is a `k` in lower case.
    let name = name.to_lowercase();
    let index = KEYWORDS
        .iter()
        .position(|words| words.contains(&name.as_str()))?;
    Some(FIRST_KEYWORD + index as u16)
}

fn is_space(c: i32) -> bool {
    matches!(c, TAB | NEW_LINE | CARRIAGE_RETURN | SPACE)
}

fn is_identifier_start(c: i32) -> bool {
    c == ch('_') || c >= 0x80 || is_letter(c)
}

/// The original leaves out 8 and 9 here and in names.
fn is_low_digit(c: i32) -> bool {
    (ch('0')..=ch('7')).contains(&c)
}

fn is_escape_hex(c: i32) -> bool {
    is_hex(c) && (is_letter(c) || is_low_digit(c))
}

pub fn expression(input: &mut Input, _: &View<()>) {
    if input.next == ch('(') {
        input.advance();
        if is_cast(input) {
            input.accept(CAST_OPEN);
        }
    } else if (0..3).all(|at| input.peek(at) == ch('<')) && skip_heredoc(input) {
        input.accept(HEREDOC_STRING);
    }
}

fn is_cast(input: &mut Input) -> bool {
    let mut at = 0;
    while is_space(input.peek(at)) {
        at += 1;
    }
    let mut name = String::new();
    while is_letter(input.peek(at)) {
        name.extend(u8::try_from(input.peek(at)).map(|c| char::from(c).to_ascii_lowercase()));
        at += 1;
    }
    while is_space(input.peek(at)) {
        at += 1;
    }
    input.peek(at) == ch(')') && CAST_TYPES.contains(&name.as_str())
}

fn skip_heredoc(input: &mut Input) -> bool {
    input.advance_by(3);
    while input.next == SPACE || input.next == TAB {
        input.advance();
    }
    let is_quoted = input.next == ch('\'');
    if is_quoted {
        input.advance();
    }
    if !is_identifier_start(input.next) {
        return false;
    }
    let mut tag = vec![input.next];
    loop {
        let next = input.advance();
        if !is_identifier_start(next) && !is_low_digit(next) {
            break;
        }
        tag.push(next);
    }
    if is_quoted {
        if input.next != ch('\'') {
            return false;
        }
        input.advance();
    }
    if !is_line_break(input.next) {
        return false;
    }
    loop {
        let is_line_start = is_line_break(input.next);
        if input.advance() < 0 {
            return false;
        }
        if is_line_start {
            while input.next == SPACE || input.next == TAB {
                input.advance();
            }
            let is_end = tag.iter().all(|c| {
                let is_same = input.next == *c;
                if is_same {
                    input.advance();
                }
                is_same
            });
            if is_end {
                return true;
            }
        }
    }
}

pub fn eof_token(input: &mut Input, _: &View<()>) {
    if input.next < 0 {
        input.accept(EOF);
    }
}

pub fn semicolon(input: &mut Input, view: &View<()>) {
    if input.next == ch('?') && view.can_shift(AUTOMATIC_SEMICOLON) && input.peek(1) == ch('>') {
        input.accept(AUTOMATIC_SEMICOLON);
    }
}

/// How long the escape is that starts here, if there is one.
fn escape_length(input: &mut Input) -> Option<isize> {
    let after = input.peek(1);
    if "nrtvef\\$\"{".chars().any(|c| ch(c) == after) {
        return Some(2);
    }
    if is_low_digit(after) {
        return (2..5).find(|at| !is_low_digit(input.peek(*at))).or(Some(5));
    }
    if after == ch('x') && is_escape_hex(input.peek(2)) {
        return Some(if is_escape_hex(input.peek(3)) { 4 } else { 3 });
    }
    if after == ch('u') && input.peek(2) == ch('{') {
        let end = (3..).find(|at| !is_escape_hex(input.peek(*at)))?;
        return (input.peek(end) == ch('}')).then_some(end + 1);
    }
    None
}

pub fn interpolated(input: &mut Input, view: &View<()>) {
    let mut has_content = false;
    loop {
        let next = input.next;
        let ends = next == ch('"')
            || next < 0
            || next == ch('$') && (is_identifier_start(input.peek(1)) || input.peek(1) == ch('{'))
            || next == ch('{') && input.peek(1) == ch('$');
        if ends {
            break;
        }
        if next == ch('\\') {
            if let Some(length) = escape_length(input) {
                if has_content {
                    break;
                }
                return input.accept_at(ESCAPE_SEQUENCE, length);
            }
        } else if !has_content && is_access(input) && view.can_shift(AFTER_INTERPOLATION) {
            break;
        }
        input.advance();
        has_content = true;
    }
    if has_content {
        input.accept(INTERPOLATED_STRING_CONTENT);
    }
}

/// Whether `[`, `->` or `?->` follows, which goes on with a variable in a text.
fn is_access(input: &mut Input) -> bool {
    let mut is_arrow = |at: isize| {
        input.peek(at) == ch('-')
            && input.peek(at + 1) == ch('>')
            && is_identifier_start(input.peek(at + 2))
    };
    is_arrow(0) || is_arrow(1) && input.next == ch('?') || input.next == ch('[')
}
