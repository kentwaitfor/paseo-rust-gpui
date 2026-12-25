//! Math in a text: which `$` and `\(` start a formula, and how the formula has to be written for the reader.

use std::ops::Range;

use super::lines::{
    FenceLine, Line, LineEnd, Lines, closes, heading_marks, indent, is_thematic_break, leaves,
    line_end, opener, quotes,
};
use crate::characters::{
    at, find, has_line_end, is_alphanumeric, is_blank, is_line_end, is_punctuation, is_space,
    is_space_or_tab, run_end, trim,
};

/// Keeps a formula apart from the Chinese, Japanese or Korean letters next to it, or the reader doesn't see it.
const HAIR_SPACE: char = '\u{200a}';

/// A text with formulas that the reader understands.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Adapted {
    pub source: String,
    /// Where the formulas are now.
    pub math: Vec<Range<usize>>,
}

/// A formula that has blocks of its own.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Block {
    pub start: usize,
    /// None while the end of the formula is missing.
    pub end: Option<usize>,
}

/// Whether there can be math at all.
fn may_have_math(source: &str) -> bool {
    source.contains('$')
        || source.contains("\\(")
        || source.contains("\\[")
        || (source.contains("```") || source.contains("~~~"))
            && source
                .as_bytes()
                .windows(4)
                .any(|part| part.eq_ignore_ascii_case(b"math"))
}

/// Whether a place is in one of the ranges, which are in order.
pub fn is_in(ranges: &[Range<usize>], place: usize) -> bool {
    let after = ranges.partition_point(|range| range.start <= place);
    after > 0 && place < ranges[after - 1].end
}

fn is_cjk(c: char) -> bool {
    matches!(
        c,
        '\u{3040}'..='\u{318f}'
            | '\u{31f0}'..='\u{31ff}'
            | '\u{3400}'..='\u{4dbf}'
            | '\u{4e00}'..='\u{9fff}'
            | '\u{ac00}'..='\u{d7af}'
            | '\u{f900}'..='\u{faff}'
            | '\u{20000}'..='\u{2ebef}'
    )
}

fn is_line_start(source: &str, index: usize) -> bool {
    index == 0 || is_line_end(at(source, index - 1))
}

/// Where code with marks around it ends.
#[derive(Clone, Copy, Debug)]
enum FenceEnd {
    Closed {
        body_end: usize,
        end: usize,
    },
    /// The quote or list around it ended first, or the text.
    Open {
        end: usize,
    },
}

impl FenceEnd {
    fn end(self) -> usize {
        match self {
            FenceEnd::Closed { end, .. } | FenceEnd::Open { end } => end,
        }
    }
}

fn fence_end(source: &str, body: usize, line: &FenceLine) -> FenceEnd {
    let mut start = body;
    while start < source.len() {
        let LineEnd {
            content_end,
            next_line,
        } = line_end(source, start);
        let quotes = quotes(source, start, content_end);
        if leaves(
            source,
            quotes,
            content_end,
            line.quotes.depth,
            line.min_indent,
        ) {
            return FenceEnd::Open { end: start };
        }
        if closes(
            source,
            quotes.offset,
            content_end,
            line.max_close_indent,
            line.fence,
        ) {
            return FenceEnd::Closed {
                body_end: start,
                end: next_line,
            };
        }
        start = next_line;
    }
    FenceEnd::Open { end: source.len() }
}

fn is_math(info: &str) -> bool {
    trim(info)
        .split(is_space)
        .next()
        .is_some_and(|word| word.eq_ignore_ascii_case("math"))
}

/// Whether a cell of the line under a table's header says how its column is aligned.
pub fn is_alignment(cell: &str) -> bool {
    let cell = cell.trim_matches([' ', '\t']);
    let cell = cell.strip_prefix(':').unwrap_or(cell);
    let cell = cell.strip_suffix(':').unwrap_or(cell);
    !cell.is_empty() && cell.bytes().all(|byte| byte == b'-')
}

fn is_table_separator(line: &str) -> bool {
    let row = trim(line);
    let row = row.strip_prefix('|').unwrap_or(row);
    let row = row.strip_suffix('|').unwrap_or(row);
    line.contains('|') && !row.is_empty() && row.split('|').all(is_alignment)
}

/// Follows whether a line is in a table.
#[derive(Clone, Copy, Debug, Default)]
struct Tables {
    is_in: bool,
    /// The next line is the one under the header.
    is_before_separator: bool,
    quote_depth: usize,
}

impl Tables {
    fn advance(&mut self, source: &str, start: usize) {
        let LineEnd {
            content_end,
            next_line,
        } = line_end(source, start);
        if self.is_in {
            if self.is_before_separator {
                self.is_before_separator = false;
            } else if !self.goes_on(&source[start..content_end]) {
                self.is_in = false;
            }
            return;
        }
        if next_line >= source.len() || !source[start..content_end].contains('|') {
            return;
        }
        let depth = quotes(source, start, content_end).depth;
        let next = &source[next_line..line_end(source, next_line).content_end];
        let next_quotes = quotes(next, 0, next.len());
        if next_quotes.depth == depth && is_table_separator(&next[next_quotes.offset..]) {
            *self = Tables {
                is_in: true,
                is_before_separator: true,
                quote_depth: depth,
            };
        }
    }

    fn goes_on(self, line: &str) -> bool {
        let quotes = quotes(line, 0, line.len());
        let rest = &line[quotes.offset..];
        if quotes.depth != self.quote_depth || !rest.contains('|') {
            return false;
        }
        let indent = indent(rest, 0, rest.len());
        let text = &rest[indent.offset..];
        indent.spaces > 3
            || heading_marks(text).is_none()
                && !text.starts_with("```")
                && !text.starts_with("~~~")
                && !is_thematic_break(text)
    }
}

/// Goes through a paragraph. A line with nothing in it ends it.
#[derive(Clone, Copy, Debug, Default)]
struct Paragraph {
    is_line_empty: bool,
}

impl Paragraph {
    /// Gives the next place, if the paragraph goes on.
    fn step(&mut self, source: &str, index: usize) -> Option<usize> {
        match source.as_bytes()[index] {
            b'\n' | b'\r' if self.is_line_empty => None,
            b'\n' | b'\r' => {
                self.is_line_empty = true;
                Some(line_end(source, index).next_line)
            }
            byte => {
                self.is_line_empty &= is_space_or_tab(byte);
                Some(index + 1)
            }
        }
    }
}

/// Where code in a line ends, if it does before the paragraph.
fn code_end(source: &str, open: usize) -> Option<usize> {
    let mut index = run_end(source, open);
    let length = index - open;
    let mut paragraph = Paragraph::default();
    while index < source.len() {
        if source.as_bytes()[index] == b'`' {
            let end = run_end(source, index);
            if end - index == length {
                return Some(end);
            }
            paragraph.is_line_empty = false;
            index = end;
        } else {
            index = paragraph.step(source, index)?;
        }
    }
    None
}

/// Where a comment or an address in `<>` ends.
fn angle_end(source: &str, open: usize) -> Option<usize> {
    if source[open..].starts_with("<!--") {
        return find(source, "-->", open + 4).map(|close| close + 3);
    }
    let rest = &source[open + 1..];
    let end = rest.find(['<', '>'])?;
    let address = &rest[..end];
    if !rest[end..].starts_with('>') || address.contains(is_space) {
        return None;
    }
    (scheme_end(address).is_some() || is_email(address)).then_some(open + 1 + end + 1)
}

/// Where the scheme of an address ends, after its colon.
pub fn scheme_end(address: &str) -> Option<usize> {
    let colon = address.find(':')?;
    let scheme = &address.as_bytes()[..colon];
    let is_scheme = (2..=32).contains(&scheme.len())
        && scheme[0].is_ascii_alphabetic()
        && scheme
            .iter()
            .all(|&byte| byte.is_ascii_alphanumeric() || b"+.-".contains(&byte));
    is_scheme.then_some(colon + 1)
}

fn is_email(address: &str) -> bool {
    address
        .split_once('@')
        .is_some_and(|(name, host)| !name.is_empty() && !host.is_empty() && !host.contains('@'))
}

/// Where the bracket is that closes the one at `open`.
fn bracket_end(source: &str, open: usize) -> Option<usize> {
    let mut depth = 1;
    let mut paragraph = Paragraph::default();
    let mut index = open + 1;
    while index < source.len() {
        let after = match source.as_bytes()[index] {
            b'\\' if index + 1 < source.len() => Some(index + 2),
            b'`' => code_end(source, index),
            b'[' => {
                depth += 1;
                None
            }
            b']' => {
                depth -= 1;
                if depth == 0 {
                    return Some(index);
                }
                None
            }
            _ => None,
        };
        index = match after {
            Some(after) => {
                paragraph.is_line_empty = false;
                after
            }
            None => paragraph.step(source, index)?,
        };
    }
    None
}

/// Where the target of an image ends.
fn target_end(source: &str, open: usize) -> Option<usize> {
    let mut depth = 0;
    let mut quote = None;
    let mut paragraph = Paragraph::default();
    let mut index = open;
    while index < source.len() {
        let byte = source.as_bytes()[index];
        if byte == b'\\' && index + 1 < source.len() {
            index += 2;
            paragraph.is_line_empty = false;
            continue;
        }
        if let Some(close) = quote {
            if byte == close {
                quote = None;
            }
        } else {
            match byte {
                b'<' => quote = Some(b'>'),
                b'"' | b'\''
                    if index > open
                        && matches!(at(source, index - 1), Some(b'\t'..=b'\r' | b' ')) =>
                {
                    quote = Some(byte);
                }
                b'(' => depth += 1,
                b')' => {
                    depth -= 1;
                    if depth == 0 {
                        return Some(index);
                    }
                }
                _ => {}
            }
        }
        index = paragraph.step(source, index)?;
    }
    None
}

fn image_end(source: &str, start: usize) -> Option<usize> {
    let after = bracket_end(source, start + 1)? + 1;
    let last = match at(source, after)? {
        b'(' => target_end(source, after),
        b'[' => bracket_end(source, after),
        _ => None,
    };
    last.map(|last| last + 1)
}

/// Whether what follows a `$` is an amount of money.
fn is_money(body: &str, is_unfinished: bool) -> bool {
    let bytes = body.as_bytes();
    if !bytes.first().is_some_and(u8::is_ascii_digit) {
        return false;
    }
    let number = bytes
        .iter()
        .take_while(|byte| byte.is_ascii_digit() || matches!(byte, b'.' | b','))
        .count();
    let rest = &body[number..];
    match rest.bytes().next() {
        // With a `$` on both sides it is no money.
        None => false,
        Some(b' ' | b'\t') => match rest.trim_start_matches([' ', '\t']).chars().next() {
            None => !is_unfinished,
            Some(next) => !CONTINUES_NUMBER.contains(next),
        },
        Some(b'!' | b')' | b':' | b';' | b'?') => true,
        Some(_) => has_money_suffix(rest),
    }
}

const CONTINUES_NUMBER: &str = "\\+-*/=<>|~≤≥≠≈×÷±∈∉⊂⊃⊆⊇∪∩→←↔⇒⇔·∙⋅";

fn has_money_suffix(rest: &str) -> bool {
    const SUFFIXES: [&str; 10] = [
        "/mo", "/yr", "/hr", "/wk", "/day", "/seat", "/user", "k", "m", "b",
    ];
    SUFFIXES.iter().any(|suffix| {
        let is_there = rest
            .get(..suffix.len())
            .is_some_and(|start| start.eq_ignore_ascii_case(suffix));
        is_there
            && rest[suffix.len()..]
                .chars()
                .next()
                .is_none_or(|next| is_space(next) || ".,;:!?()[]\"'".contains(next))
    })
}

/// Whether it is a command of a shell, or words.
fn is_shell_or_prose(body: &str) -> bool {
    if !body.contains(is_space) {
        return false;
    }
    if let Some(argument) = after_variable(body)
        && !argument.starts_with([
            '=', '<', '>', '+', '*', '/', '^', '|', '≤', '≥', '≠', '≈', '×', '∈', '→', '\\',
        ])
    {
        return true;
    }
    !body.contains(|c| "\\^_=<>+*/{}|~≤≥≠≈×∈→".contains(c)) && has_words(body)
}

/// What follows the name of a variable, such as `HOME`.
fn after_variable(body: &str) -> Option<&str> {
    let end = body.find(is_space)?;
    let name = &body.as_bytes()[..end];
    let is_name = name.len() >= 2
        && !name[0].is_ascii_digit()
        && name
            .iter()
            .all(|&byte| byte.is_ascii_uppercase() || byte.is_ascii_digit() || byte == b'_');
    let rest = body[end..].trim_start_matches(is_space);
    (is_name && !rest.contains(['\n', '\r', '\u{2028}', '\u{2029}'])).then_some(rest)
}

/// Whether there are two words of small letters next to each other.
fn has_words(body: &str) -> bool {
    /// Whether a word starts here, or ends here if the letters come from the end.
    fn has_word(mut bytes: impl Iterator<Item = u8>) -> bool {
        let mut letters = 0;
        loop {
            match bytes.next() {
                Some(b'a'..=b'z') => letters += 1,
                Some(byte) if byte.is_ascii_alphanumeric() || byte == b'_' => return false,
                _ => return letters >= 3,
            }
        }
    }
    let parts = || body.split(is_space).filter(|part| !part.is_empty());
    parts()
        .zip(parts().skip(1))
        .any(|(one, two)| has_word(one.bytes().rev()) && has_word(two.bytes()))
}

/// Whether math can start with the `$` at a place.
fn may_open(source: &str, dollar: usize) -> bool {
    let before = dollar.checked_sub(1).and_then(|before| at(source, before));
    let is_free = !matches!(before, Some(b'\\' | b'$')) && !is_alphanumeric(before);
    let after = at(source, dollar + 1);
    is_free && !matches!(after, None | Some(b'$' | b'\t'..=b'\r' | b' '))
}

/// Where the math in a line that starts at a `$` ends.
pub fn inline_end(source: &str, dollar: usize) -> Option<usize> {
    if !may_open(source, dollar) {
        return None;
    }
    let mut index = dollar + 1;
    loop {
        match at(source, index)? {
            b'\n' | b'\r' | b'`' => return None,
            b'\\' if is_line_end(at(source, index + 1)) => return None,
            b'\\' => index += 2,
            b'$' => break,
            _ => index += 1,
        }
    }
    let after = at(source, index + 1);
    let ends_with_space = matches!(at(source, index - 1), Some(b'\t'..=b'\r' | b' '));
    if after == Some(b'$') || ends_with_space || is_alphanumeric(after) {
        return None;
    }
    let body = &source[dollar + 1..index];
    (!is_money(body, false) && !is_shell_or_prose(body)).then_some(index + 1)
}

/// Whether the `$` at a place starts math whose end is still missing.
pub fn is_unfinished_inline(source: &str, dollar: usize) -> bool {
    if !may_open(source, dollar) {
        return false;
    }
    let rest = &source[dollar + 1..];
    let is_open = !has_line_end(rest) && !rest.contains('`') && !rest.contains("$$");
    is_open && !is_money(rest, true) && !is_shell_or_prose(rest)
}

/// Where math in `\(` and `\)` ends.
pub fn parenthesis_end(source: &str, open: usize) -> Option<usize> {
    let mut index = open + 2;
    loop {
        match at(source, index)? {
            b'\n' | b'\r' => return None,
            b'\\' => match at(source, index + 1)? {
                b')' => return (!is_blank(&source[open + 2..index])).then_some(index + 2),
                b'\n' | b'\r' => return None,
                _ => index += 2,
            },
            _ => index += 1,
        }
    }
}

fn is_before_fence(source: &str, index: usize, max_indent: usize) -> bool {
    if !is_line_start(source, index) {
        return false;
    }
    let end = line_end(source, index).content_end;
    opener(source, quotes(source, index, end).offset, end, max_indent).is_some()
}

/// Where math in `\[` and `\]` ends. Numbers alone are a reference to a source.
pub fn bracket_math_end(source: &str, open: usize, max_fence_indent: usize) -> Option<usize> {
    let mut index = open + 2;
    loop {
        let byte = at(source, index)?;
        if is_before_fence(source, index, max_fence_indent) {
            return None;
        }
        if byte != b'\\' {
            index += 1;
            continue;
        }
        if at(source, index + 1)? == b']' {
            let body = trim(&source[open + 2..index]);
            let is_reference = body
                .chars()
                .all(|c| c.is_ascii_digit() || is_space(c) || matches!(c, ',' | '.' | '-'));
            return (!is_reference).then_some(index + 2);
        }
        index += 2;
    }
}

/// Where math in `$$` ends.
pub fn display_end(source: &str, open: usize, max_fence_indent: usize) -> Option<usize> {
    let mut index = open + 2;
    if at(source, index) == Some(b'$') {
        return None;
    }
    loop {
        let byte = at(source, index)?;
        if is_before_fence(source, index, max_fence_indent) {
            return None;
        }
        match byte {
            b'\\' => {
                at(source, index + 1)?;
                index += 2;
            }
            b'$' if at(source, index + 1) == Some(b'$') => {
                let is_longer = at(source, index + 2) == Some(b'$');
                return (!is_longer && !is_blank(&source[open + 2..index])).then_some(index + 2);
            }
            _ => index += 1,
        }
    }
}

/// Replaces characters that have no backslash before them. The function also gets those that have one.
fn replace(body: &str, replacement: impl Fn(char, bool) -> Option<&'static str>) -> String {
    let mut out = String::with_capacity(body.len());
    let mut chars = body.chars();
    while let Some(c) = chars.next() {
        if c != '\\' {
            match replacement(c, false) {
                Some(text) => out.push_str(text),
                None => out.push(c),
            }
            continue;
        }
        let Some(escaped) = chars.next() else {
            out.push('\\');
            break;
        };
        match replacement(escaped, true) {
            Some(text) => out.push_str(text),
            None => out.extend(['\\', escaped]),
        }
    }
    out
}

fn escape_dollars(body: &str) -> String {
    replace(body, |c, is_escaped| {
        (c == '$' && !is_escaped).then_some("\\$")
    })
}

/// Writes the lines of a formula so that they don't end the cell of a table.
fn escape_pipes(body: &str) -> String {
    replace(body, |c, is_escaped| match (c, is_escaped) {
        ('|', false) => Some("\\vert "),
        ('|', true) => Some("\\Vert "),
        _ => None,
    })
}

fn without_comment(line: &str) -> &str {
    let bytes = line.as_bytes();
    let mut index = 0;
    while index < bytes.len() {
        match bytes[index] {
            b'\\' => index += 2,
            b'%' => return &line[..index],
            _ => index += 1,
        }
    }
    line
}

/// The lines of a text, whatever ends them.
fn lines(text: &str) -> impl Iterator<Item = &str> {
    let mut start = Some(0);
    std::iter::from_fn(move || {
        let LineEnd {
            content_end,
            next_line,
        } = line_end(text, start?);
        let line = &text[start?..content_end];
        start = (next_line > content_end).then_some(next_line);
        Some(line)
    })
}

/// Puts a formula on one line. The reader takes math out of a paragraph, so a line of it could start another block.
/// To TeX the end of a line is a space.
fn on_one_line(body: &str, quote_depth: usize) -> String {
    if !has_line_end(body) {
        return body.to_owned();
    }
    let mut out = String::with_capacity(body.len());
    for (index, line) in lines(body).enumerate() {
        let line = without_comment(line);
        let line = trim(if index == 0 {
            line
        } else {
            without_quotes(line, quote_depth)
        });
        if !line.is_empty() {
            if !out.is_empty() {
                out.push(' ');
            }
            out.push_str(line);
        }
    }
    out
}

/// A line without the marks of the quotes around it. It can lose more marks than there are quotes.
fn without_quotes(line: &str, depth: usize) -> &str {
    if depth == 0 {
        line
    } else {
        &line[quotes(line, 0, line.len()).offset..]
    }
}

fn without_indent(line: &str, max: usize) -> String {
    let mut removed = 0;
    for (index, byte) in line.bytes().enumerate() {
        match byte {
            _ if removed >= max => return line[index..].to_owned(),
            b' ' => removed += 1,
            b'\t' => {
                removed += 4 - removed % 4;
                if removed > max {
                    return " ".repeat(removed - max) + &line[index + 1..];
                }
            }
            _ => return line[index..].to_owned(),
        }
    }
    String::new()
}

fn format_fence(body: &str, line: &FenceLine) -> String {
    let body: Vec<_> = lines(body)
        .map(|body| without_indent(without_quotes(body, line.quotes.depth), line.content_indent))
        .collect();
    let body = body.join("\n");
    let body = on_one_line(&escape_dollars(body.trim_matches('\n')), 0);
    format!("{}$${body}$$", line.prefix)
}

/// Whether the text goes on right after a formula.
fn needs_empty_line(source: &str, after: usize) -> bool {
    after < source.len() && !is_blank(&source[after..line_end(source, after).content_end])
}

fn ends_with_text(out: &str) -> bool {
    match out.strip_suffix('\n') {
        None => !out.is_empty(),
        Some(before) => !is_blank(before.rsplit('\n').next().unwrap_or(before)),
    }
}

/// Where something ends in which there is no math, such as code.
fn opaque_end(source: &str, index: usize) -> Option<usize> {
    match source.as_bytes()[index] {
        b'`' => Some(code_end(source, index).unwrap_or_else(|| run_end(source, index))),
        b'<' => Some(angle_end(source, index).unwrap_or(index + 1)),
        b'!' if at(source, index + 1) == Some(b'[') => {
            Some(image_end(source, index).unwrap_or(index + 1))
        }
        _ => None,
    }
}

/// A formula that ends, without a fence around it.
#[derive(Clone, Copy, Debug)]
enum Formula {
    /// `$x$`
    Inline { end: usize },
    /// `\(x\)`
    Parenthesis { end: usize },
    /// `$$x$$` or `\[x\]`
    Display { end: usize },
}

impl Formula {
    fn end(self) -> usize {
        match self {
            Formula::Inline { end } | Formula::Parenthesis { end } | Formula::Display { end } => {
                end
            }
        }
    }
}

/// The formula at a backslash or a dollar. If there is none, it gives where to go on.
fn formula(source: &str, index: usize, max_fence_indent: usize) -> Result<Formula, usize> {
    let next = at(source, index + 1);
    if source.as_bytes()[index] == b'\\' {
        let formula = match next {
            Some(b'(') => parenthesis_end(source, index).map(|end| Formula::Parenthesis { end }),
            Some(b'[') => bracket_math_end(source, index, max_fence_indent)
                .map(|end| Formula::Display { end }),
            _ => None,
        };
        return formula.ok_or(index + if is_punctuation(next) { 2 } else { 1 });
    }
    if next == Some(b'$') {
        return match display_end(source, index, max_fence_indent) {
            Some(end) => Ok(Formula::Display { end }),
            None => Err(run_end(source, index)),
        };
    }
    inline_end(source, index)
        .map(|end| Formula::Inline { end })
        .ok_or(index + 1)
}

/// What is at a place of the text.
enum Step<'s> {
    /// Goes on there. Nothing before it is math.
    Skip { to: usize, is_code: bool },
    Fence {
        line: FenceLine<'s>,
        body: usize,
        end: FenceEnd,
    },
    /// A character of a line.
    Text,
}

/// Goes through a text, and leaves out what can't be math.
struct Cursor {
    lines: Lines,
    content_end: usize,
    next_line: usize,
    max_fence_indent: usize,
}

impl Cursor {
    fn step<'s>(&mut self, source: &'s str, index: usize) -> Step<'s> {
        if index >= self.next_line {
            LineEnd {
                content_end: self.content_end,
                next_line: self.next_line,
            } = line_end(source, index);
            if is_line_start(source, index) {
                match self.lines.next(source, index, self.content_end) {
                    Line::Blank => {
                        return Step::Skip {
                            to: self.next_line,
                            is_code: false,
                        };
                    }
                    Line::IndentedCode => {
                        return Step::Skip {
                            to: self.next_line,
                            is_code: true,
                        };
                    }
                    Line::Fence(line) => {
                        let end = fence_end(source, self.next_line, &line);
                        return Step::Fence {
                            line,
                            body: self.next_line,
                            end,
                        };
                    }
                    Line::Text { container_indent } => self.max_fence_indent = container_indent + 3,
                }
            } else {
                self.lines.is_in_paragraph = true;
            }
        }
        if index == self.content_end {
            return Step::Skip {
                to: self.next_line,
                is_code: false,
            };
        }
        match opaque_end(source, index) {
            Some(to) => Step::Skip { to, is_code: false },
            None => Step::Text,
        }
    }

    fn new() -> Self {
        Self {
            lines: Lines::default(),
            content_end: 0,
            next_line: 0,
            max_fence_indent: 3,
        }
    }
}

/// The formula in a fence, if there is something in it.
fn fenced<'s>(
    source: &'s str,
    line: &FenceLine,
    body: usize,
    end: FenceEnd,
) -> Option<(&'s str, usize)> {
    let FenceEnd::Closed { body_end, end } = end else {
        return None;
    };
    let body = &source[body..body_end];
    let is_filled = || lines(body).any(|body| !is_blank(without_quotes(body, line.quotes.depth)));
    (is_math(line.info) && is_filled()).then_some((body, end))
}

/// Where the formulas in a text are.
pub fn scan(source: &str) -> Vec<Range<usize>> {
    let mut ranges = Vec::new();
    if !may_have_math(source) {
        return ranges;
    }
    let mut cursor = Cursor::new();
    let mut index = 0;
    while index < source.len() {
        index = match cursor.step(source, index) {
            Step::Skip { to, .. } => to,
            Step::Fence { line, body, end } => {
                if let Some((_, end)) = fenced(source, &line, body, end) {
                    ranges.push(index..end);
                }
                end.end()
            }
            Step::Text if matches!(source.as_bytes()[index], b'\\' | b'$') => {
                match formula(source, index, cursor.max_fence_indent) {
                    Ok(formula) => {
                        ranges.push(index..formula.end());
                        formula.end()
                    }
                    Err(next) => next,
                }
            }
            Step::Text => index + 1,
        };
    }
    ranges
}

/// Writes all formulas in the way that the reader knows, and all other `$` as text.
pub fn adapt(source: &str) -> Adapted {
    if !may_have_math(source) {
        return Adapted {
            source: source.to_owned(),
            math: Vec::new(),
        };
    }
    let mut out = Adapted {
        source: String::with_capacity(source.len() + 16),
        math: Vec::new(),
    };
    let mut tables = Tables::default();
    let mut cursor = Cursor::new();
    let mut index = 0;
    while index < source.len() {
        if index >= cursor.next_line && is_line_start(source, index) {
            tables.advance(source, index);
        }
        let next = match cursor.step(source, index) {
            Step::Skip { to, is_code } => {
                tables.is_in &= !is_code;
                to
            }
            Step::Fence { line, body, end } => {
                tables.is_in = false;
                match fenced(source, &line, body, end) {
                    Some((body, end)) => {
                        out.push_fence(source, &line, body, end);
                        index = end;
                        continue;
                    }
                    None => end.end(),
                }
            }
            Step::Text => match source.as_bytes()[index] {
                b'\\' | b'$' => match formula(source, index, cursor.max_fence_indent) {
                    Ok(formula) => {
                        let quote_depth = cursor.lines.quote_depth;
                        out.push(source, index, formula, tables.is_in, quote_depth);
                        index = formula.end();
                        continue;
                    }
                    Err(next) if source.as_bytes()[index] == b'$' => {
                        out.source.push_str(&"\\$".repeat(next - index));
                        index = next;
                        continue;
                    }
                    Err(next) => next,
                },
                _ => {
                    let rest = &source.as_bytes()[index + 1..cursor.content_end.max(index + 1)];
                    let stop = rest.iter().position(|byte| b"!$\\`<".contains(byte));
                    index + 1 + stop.unwrap_or(rest.len())
                }
            },
        };
        out.source.push_str(&source[index..next]);
        index = next;
    }
    out
}

impl Adapted {
    fn push(
        &mut self,
        source: &str,
        start: usize,
        formula: Formula,
        is_in_table: bool,
        quote_depth: usize,
    ) {
        let end = formula.end();
        let text = match formula {
            Formula::Inline { .. } => {
                let body = &source[start + 1..end - 1];
                if is_in_table {
                    format!("${}$", escape_pipes(body))
                } else {
                    format!("${body}$")
                }
            }
            Formula::Parenthesis { .. } => {
                let body = escape_dollars(trim(&source[start + 2..end - 2]));
                if is_in_table {
                    format!("${}$", escape_pipes(&body))
                } else {
                    format!("${body}$")
                }
            }
            Formula::Display { .. } => {
                let mut body = escape_dollars(&source[start + 2..end - 2]);
                if is_in_table && !has_line_end(&body) {
                    body = escape_pipes(&body);
                }
                format!("$${}$$", on_one_line(&body, quote_depth))
            }
        };
        if source[..start].chars().next_back().is_some_and(is_cjk)
            && !self.source.ends_with(HAIR_SPACE)
        {
            self.source.push(HAIR_SPACE);
        }
        self.push_math(&text);
        if source[end..].chars().next().is_some_and(is_cjk) {
            self.source.push(HAIR_SPACE);
        }
    }

    fn push_math(&mut self, text: &str) {
        let start = self.source.len();
        self.source.push_str(text);
        self.math.push(start..self.source.len());
    }

    fn push_fence(&mut self, source: &str, line: &FenceLine, body: &str, end: usize) {
        let is_unquoted = line.quotes.depth == 0;
        let starts_item = line.is_in_list && line.prefix != line.continuation_prefix();
        if is_unquoted && !starts_item && ends_with_text(&self.source) {
            self.source.push('\n');
        }
        self.push_math(&format_fence(body, line));
        if let Some(math) = self.math.last_mut() {
            math.start += line.prefix.len();
        }
        if is_line_end(at(source, end - 1)) {
            self.source.push('\n');
            if is_unquoted && needs_empty_line(source, end) {
                self.source.push('\n');
            }
        }
    }
}

/// Where the formulas are that go over several lines, so that nobody splits the text inside of one. An unfinished one
/// is the last.
pub fn blocks(source: &str) -> Vec<Block> {
    let mut blocks = Vec::new();
    if !may_have_math(source) {
        return blocks;
    }
    let mut cursor = Cursor::new();
    let mut index = 0;
    while index < source.len() {
        index = match cursor.step(source, index) {
            Step::Skip { to, .. } => to,
            Step::Fence { line, end, .. } => {
                if is_math(line.info) {
                    let is_closed = matches!(end, FenceEnd::Closed { .. });
                    blocks.push(Block {
                        start: index,
                        end: is_closed.then_some(end.end()),
                    });
                }
                end.end()
            }
            Step::Text => {
                let next = at(source, index + 1);
                let is_bracket = match source.as_bytes()[index] {
                    b'\\' if next == Some(b'[') => true,
                    b'\\' => {
                        index += if is_punctuation(next) { 2 } else { 1 };
                        continue;
                    }
                    b'$' if next == Some(b'$') => false,
                    _ => {
                        index += 1;
                        continue;
                    }
                };
                match formula(source, index, cursor.max_fence_indent) {
                    Ok(formula) => {
                        let end = formula.end();
                        if has_line_end(&source[index + 2..end - 2]) {
                            blocks.push(Block {
                                start: index,
                                end: Some(end),
                            });
                        }
                        end
                    }
                    Err(next) if is_bracket && find(source, "\\]", index + 2).is_some() => next,
                    Err(next) if !is_bracket && next - index != 2 => next,
                    Err(_) => {
                        blocks.push(Block {
                            start: index,
                            end: None,
                        });
                        break;
                    }
                }
            }
        };
    }
    blocks
}
