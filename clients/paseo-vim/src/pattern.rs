//! Expressions as people write them after `/` and in `:s`: those of JavaScript, or those of Vim.

use std::cell::RefCell;
use std::fmt;
use std::ops::Range;

use regress::{Flags, Regex};

use crate::units::{Scanner, is_latin};

/// An expression that cannot be read, in the words of the browser.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Unreadable(pub String);

#[derive(Debug)]
pub struct Pattern {
    source: String,
    ignores_case: bool,
    plain: Regex,
    /// The same for searching in the text, where some of JavaScript's leniency is missing.
    strict: RefCell<Option<Result<Search, Unreadable>>>,
}

fn flags(ignores_case: bool, unicode: bool) -> Flags {
    Flags {
        icase: ignores_case,
        multiline: true,
        unicode,
        ..Flags::default()
    }
}

fn read(source: &str, flags: Flags, shown: &str) -> Result<Regex, Unreadable> {
    Regex::with_flags(source, flags).map_err(|error| {
        let reason = reason(&error.text, source);
        Unreadable(format!(
            "SyntaxError: Invalid regular expression: /{source}/{shown}: {reason}"
        ))
    })
}

/// What Chromium says about it.
fn reason(error: &str, source: &str) -> String {
    let said = match error {
        "Unbalanced parenthesis" if opens(source) => "Unterminated group",
        "Unbalanced parenthesis" => "Unmatched ')'",
        "Unbalanced bracket" => "Unterminated character class",
        "Range values reversed, start char code is greater than end char code." => {
            "Range out of order in character class"
        }
        "Invalid atom character" if is_lone(source) => "Lone quantifier brackets",
        "Invalid atom character" => "Nothing to repeat",
        "Incomplete escape" => "\\ at end of pattern",
        "Invalid quantifier" => "numbers out of order in {} quantifier",
        "Invalid character escape" => "Invalid escape",
        other => other,
    };
    said.to_owned()
}

/// Whether the first sign that cannot be there is a bracket, and not one that repeats nothing.
fn is_lone(source: &str) -> bool {
    let (mut repeats, mut at) = (false, 0);
    while let Some(letter) = source[at..].chars().next() {
        let after = at + letter.len_utf8();
        at = after;
        let count = letter == '{';
        let count = count.then(|| count_end(&source[after..])).flatten();
        match letter {
            '\\' => {
                at += source[after..].chars().next().map_or(0, char::len_utf8);
                repeats = true;
            }
            '[' => {
                let mut rest = source[after..].char_indices();
                while let Some((offset, letter)) = rest.next() {
                    at = after + offset + letter.len_utf8();
                    match letter {
                        '\\' => _ = rest.next(),
                        ']' => break,
                        _ => {}
                    }
                }
                repeats = true;
            }
            '*' | '+' | '?' if !repeats => return false,
            '{' if count.is_some() && !repeats => return false,
            '{' if count.is_none() => return true,
            '}' | ']' => return true,
            '*' | '+' | '?' | '{' => {
                at += count.unwrap_or(0);
                at += usize::from(source[at..].starts_with('?'));
                repeats = false;
            }
            '(' => {
                at += usize::from(source[at..].starts_with('?'));
                repeats = false;
            }
            '|' | '^' | '$' => repeats = false,
            _ => repeats = true,
        }
    }
    false
}

/// Where the numbers of a `{2,3}` end, with its bracket.
fn count_end(rest: &str) -> Option<usize> {
    let end = rest.find('}')?;
    let (first, last) = rest[..end].split_once(',').unwrap_or((&rest[..end], ""));
    let is_number = |text: &str| text.bytes().all(|byte| byte.is_ascii_digit());
    (!first.is_empty() && is_number(first) && is_number(last)).then_some(end + 1)
}

/// Whether more groups are opened than closed.
fn opens(source: &str) -> bool {
    let (mut depth, mut in_class) = (0, false);
    let mut letters = source.chars();
    while let Some(letter) = letters.next() {
        match letter {
            '\\' => {
                letters.next();
            }
            '[' => in_class = true,
            ']' => in_class = false,
            '(' if !in_class => depth += 1,
            ')' if !in_class => depth -= 1,
            _ => {}
        }
        if depth < 0 {
            return false;
        }
    }
    depth > 0
}

/// How JavaScript shows the source of an expression.
fn shown(source: &str) -> String {
    if source.is_empty() {
        return "(?:)".to_owned();
    }
    let (mut out, mut is_escaped, mut in_class) = (String::new(), false, false);
    for letter in source.chars() {
        match letter {
            '\n' => out += if is_escaped { "n" } else { "\\n" },
            '\r' => out += if is_escaped { "r" } else { "\\r" },
            '/' if !is_escaped && !in_class => out += "\\/",
            _ => out.push(letter),
        }
        if is_escaped {
            is_escaped = false;
        } else {
            match letter {
                '\\' => is_escaped = true,
                '[' => in_class = true,
                ']' => in_class = false,
                _ => {}
            }
        }
    }
    out
}

impl Pattern {
    pub fn new(source: &str, ignores_case: bool) -> Result<Self, Unreadable> {
        let name = if ignores_case { "im" } else { "m" };
        Ok(Self {
            plain: read(source, flags(ignores_case, false), name)?,
            source: shown(source),
            ignores_case,
            strict: RefCell::default(),
        })
    }

    /// One for single lines, which the browser shows without the flag for several.
    pub fn for_lines(source: &str, ignores_case: bool) -> Result<Self, Unreadable> {
        let name = if ignores_case { "i" } else { "" };
        Ok(Self {
            plain: read(source, flags(ignores_case, false), name)?,
            source: shown(source),
            ignores_case,
            strict: RefCell::default(),
        })
    }

    /// What it finds first in a line.
    pub fn first_in(&self, line: &str) -> Option<String> {
        self.plain
            .find(line)
            .map(|found| line[found.range()].to_owned())
    }

    pub fn source(&self) -> &str {
        &self.source
    }

    pub const fn ignores_case(&self) -> bool {
        self.ignores_case
    }

    pub fn is_same(&self, other: &Self) -> bool {
        (self.ignores_case, &self.source) == (other.ignores_case, &other.source)
    }

    pub fn is_in(&self, line: &str) -> bool {
        self.plain.find(line).is_some()
    }

    /// Its matches cannot be shown if JavaScript's strict reading refuses it.
    pub fn can_be_shown(&self) -> bool {
        Search::new(&self.source, self.ignores_case).is_ok()
    }

    /// The same expression for looking through the text.
    pub fn search(&self) -> Result<Search, Unreadable> {
        let mut strict = self.strict.borrow_mut();
        strict
            .get_or_insert_with(|| Search::new(&escape_braces(&self.source), self.ignores_case))
            .clone()
    }
}

impl fmt::Display for Pattern {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        let flags = if self.ignores_case { "im" } else { "m" };
        write!(formatter, "/{}/{flags}", self.source)
    }
}

/// Braces that do not say how often something comes are braces.
fn escape_braces(source: &str) -> String {
    let mut out = String::new();
    let mut rest = source;
    while let Some(letter) = rest.chars().next() {
        let taken = match letter {
            '\\' => 1 + rest[1..].chars().next().map_or(0, char::len_utf8),
            '{' => counted(rest).unwrap_or(0),
            '}' => 0,
            _ => letter.len_utf8(),
        };
        if taken == 0 {
            out.push('\\');
        }
        let taken = taken.max(1);
        out += &rest[..taken];
        rest = &rest[taken..];
    }
    out
}

/// How long `{2}`, `{2,}`, `{2,3}` or `{,3}` is.
fn counted(text: &str) -> Option<usize> {
    let mut scanner = Scanner::new(text);
    scanner.next();
    let least = scanner.number().is_some();
    let has_comma = scanner.eat(",");
    let most = has_comma && scanner.number().is_some();
    ((least || most) && scanner.eat("}")).then(|| scanner.at())
}

/// Where something was found, and what its groups are.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Found {
    pub range: Range<usize>,
    /// The first one is the whole. A group that took no part is `None`.
    pub groups: Vec<Option<String>>,
}

/// An expression that looks through the text.
#[derive(Debug, Clone)]
pub struct Search {
    regex: Regex,
    /// It can go on over the break of a line.
    crosses_lines: bool,
}

impl Search {
    pub fn new(source: &str, ignores_case: bool) -> Result<Self, Unreadable> {
        let name = if ignores_case { "gimu" } else { "gmu" };
        Ok(Self {
            regex: read(source, flags(ignores_case, true), name)?,
            crosses_lines: crosses_lines(source),
        })
    }

    /// All matches in a part of the text, as CodeMirror finds them.
    pub fn over<'text>(&self, text: &'text str, within: Range<usize>) -> Matches<'_, 'text> {
        let from = text.ceil_char_boundary(within.start);
        let to = text.floor_char_boundary(within.end);
        let start = if self.crosses_lines {
            from
        } else {
            text[..from].rfind('\n').map_or(0, |at| at + 1)
        };
        let end = if self.crosses_lines {
            chunk_end(text, from + CHUNK, to)
        } else {
            line_end(text, start).min(to)
        };
        Matches {
            search: self,
            text,
            to,
            at: from,
            seen: start..end.max(start),
            last_end: None,
        }
    }
}

/// So much is looked through at once if lines do not matter.
const CHUNK: usize = 5000;

fn chunk_end(text: &str, at: usize, to: usize) -> usize {
    if at >= to {
        to
    } else {
        line_end(text, text.floor_char_boundary(at))
    }
}

fn line_end(text: &str, from: usize) -> usize {
    text[from..].find('\n').map_or(text.len(), |at| from + at)
}

fn next_letter(text: &str, at: usize) -> usize {
    text[at..]
        .chars()
        .next()
        .map_or(at + 1, |letter| at + letter.len_utf8())
}

fn crosses_lines(source: &str) -> bool {
    let escapes = ["\\s", "\\W", "\\D", "\\n", "\\r", "\n", "\r", "[^"];
    escapes.iter().any(|escape| source.contains(escape))
}

pub struct Matches<'search, 'text> {
    search: &'search Search,
    text: &'text str,
    to: usize,
    at: usize,
    /// The line or the lines it looks through at the moment.
    seen: Range<usize>,
    last_end: Option<usize>,
}

impl Matches<'_, '_> {
    fn found_from(&self, from: usize) -> Option<Found> {
        let seen = &self.text[self.seen.clone()];
        let from = from
            .checked_sub(self.seen.start)
            .filter(|from| *from <= seen.len())?;
        let found = self.search.regex.find_from(seen, from).next()?;
        let groups = found.groups();
        Some(Found {
            range: self.seen.start + found.start()..self.seen.start + found.end(),
            groups: groups
                .map(|group| group.map(|range| seen[range].to_owned()))
                .collect(),
        })
    }

    fn next_in_line(&mut self) -> Option<Found> {
        loop {
            let found = (self.at <= self.to)
                .then(|| self.found_from(self.at))
                .flatten();
            if let Some(found) = found {
                let Range { start, end } = found.range;
                self.at = if start == end {
                    next_letter(self.text, end)
                } else {
                    end
                };
                if start == self.seen.end {
                    self.next_line();
                }
                if start < end || self.last_end.is_none_or(|last| start > last) {
                    self.last_end = Some(end);
                    return Some(found);
                }
            } else if self.seen.end < self.to {
                self.next_line();
                self.at = self.seen.start;
            } else {
                return None;
            }
        }
    }

    fn next_line(&mut self) {
        let start = self.seen.end + 1;
        self.seen = if start > self.to {
            // There is an empty line behind the last one, which nothing is found in.
            start..start
        } else {
            start..line_end(self.text, start).min(self.to)
        };
    }

    fn next_across_lines(&mut self) -> Option<Found> {
        loop {
            let mut found = self.found_from(self.at);
            let is_empty_here = |found: &Found| found.range == (self.at..self.at);
            if found.as_ref().is_some_and(is_empty_here) {
                found = self.found_from(next_letter(self.text, self.at));
            }
            if let Some(found) = found {
                let Range { start, end } = found.range;
                if self.seen.end >= self.to || end + 10 <= self.seen.end {
                    self.at = if start == end {
                        next_letter(self.text, end)
                    } else {
                        end
                    };
                    return Some(found);
                }
            }
            if self.seen.end == self.to {
                return None;
            }
            let twice = self.seen.start + self.seen.len() * 2;
            self.seen.end = chunk_end(self.text, twice, self.to);
        }
    }
}

impl Iterator for Matches<'_, '_> {
    type Item = Found;

    fn next(&mut self) -> Option<Found> {
        if self.search.crosses_lines {
            self.next_across_lines()
        } else {
            self.next_in_line()
        }
    }
}

/// Makes an expression of Vim one of JavaScript.
pub fn from_vim(source: &str) -> String {
    let mut specials = "|(){+?";
    let mut out = String::new();
    let mut letters = source.chars();
    while let Some(letter) = letters.next() {
        if letter != '\\' {
            let is_special = "[|(){+*?.$^<>".contains(letter) && specials.contains(letter);
            match edge(letter).filter(|_| is_special) {
                Some(edge) => out += edge,
                None if is_special => out.extend(['\\', letter]),
                None => out.push(letter),
            }
            continue;
        }
        // A break of a line cannot be escaped.
        let Some(next) = letters.next() else {
            out.push('\\');
            break;
        };
        let mode = match next {
            'V' => Some("|(){+?*.[$^"),
            'M' => Some("|(){+?*.["),
            'm' => Some("|(){+?"),
            'v' => Some("<>"),
            _ => None,
        };
        if next == '}' || specials.contains(next) {
            out.push(next);
        } else if let Some(mode) = mode {
            specials = mode;
        } else if let Some(edge) = edge(next) {
            out += edge;
        } else {
            out.extend(['\\', next]);
        }
    }
    if let Some((before, after)) = out.split_once("\\zs") {
        out = format!("(?<={before}){after}");
    }
    if let Some((before, after)) = out.split_once("\\ze") {
        out = format!("{before}(?={after})");
    }
    out
}

/// Where a word starts or ends.
const fn edge(letter: char) -> Option<&'static str> {
    match letter {
        '>' => Some("(?<=[\\w])(?=[^\\w]|$)"),
        '<' => Some("(?<=[^\\w]|^)(?=[\\w])"),
        _ => None,
    }
}

/// Makes what Vim writes in place of a match what [`filled`] understands.
pub fn replacement_from_vim(text: &str) -> String {
    let letters: Vec<_> = text.chars().collect();
    let mut out = String::new();
    let mut is_escaped = false;
    // It starts before the first letter, as the original does.
    let mut at = 0;
    while at <= letters.len() {
        let letter = at.checked_sub(1).map(|at| letters[at]);
        let next = letters.get(at).copied();
        at += 1;
        let written = match (letter, next) {
            (Some('\\'), Some('n')) => Some('\n'),
            (Some('\\'), Some('r')) => Some('\r'),
            (Some('\\'), Some('t')) => Some('\t'),
            _ => None,
        };
        if let Some(written) = written {
            out.push(written);
            at += 1;
        } else if is_escaped {
            out.extend(letter);
            is_escaped = false;
        } else if letter == Some('\\') {
            is_escaped = true;
            match next {
                Some('0'..='9' | '$') => out.push('$'),
                Some('/' | '\\') => {}
                _ => out.push('\\'),
            }
        } else {
            if letter == Some('$') {
                out.push('$');
            }
            out.extend(letter);
            if next == Some('/') {
                out.push('\\');
            }
        }
    }
    out
}

/// Makes what is written after an expression of JavaScript what [`filled`] understands.
pub fn replacement(text: &str) -> String {
    let mut marked = String::new();
    let mut letters = text.chars().peekable();
    while let Some(letter) = letters.next() {
        marked.push(letter);
        if letter != '\\' && letters.next_if_eq(&'&').is_some() {
            marked += "$&";
        }
    }
    let mut out = String::new();
    let mut scanner = Scanner::new(&marked);
    while !scanner.is_done() {
        out += scanner.eat_while(|letter| letter != '\\');
        let escapes = [
            ("\\/", '/'),
            ("\\\\", '\\'),
            ("\\n", '\n'),
            ("\\r", '\r'),
            ("\\t", '\t'),
            ("\\&", '&'),
        ];
        let escape = escapes.iter().find(|(escape, _)| scanner.eat(escape));
        match escape {
            Some((_, letter)) => out.push(*letter),
            None => out.extend(scanner.next()),
        }
    }
    out
}

/// Puts what was found in the place of `$1` and its like.
pub fn filled(replacement: &str, groups: &[Option<String>]) -> String {
    // A group that took no part is written like this in Paseo.
    let group = |at: usize| groups[at].as_deref().unwrap_or("undefined");
    let mut out = String::new();
    let mut scanner = Scanner::new(replacement);
    while let Some(letter) = scanner.next() {
        if letter != '$' {
            out.push(letter);
        } else if scanner.eat("$") {
            out.push('$');
        } else if scanner.eat("&") {
            out += group(0);
        } else {
            let digits = scanner.rest().bytes().take(3);
            let digits = digits.take_while(u8::is_ascii_digit).count();
            let digits = scanner.rest()[..digits].to_owned();
            scanner.eat(&digits);
            let known = (1..=digits.len()).rev().find_map(|end| {
                let at: usize = digits[..end].parse().ok()?;
                (at < groups.len()).then(|| (at, &digits[end..]))
            });
            match known {
                Some((at, rest)) => out.extend([group(at), rest]),
                None => out.extend(["$", &*digits]),
            }
        }
    }
    out
}

/// Makes an expression that finds just this text.
pub fn escaped(text: &str) -> String {
    let mut out = String::new();
    for letter in text.chars() {
        if ".?*+$[]/\\(){}|-".contains(letter) {
            out.push('\\');
        }
        out.push(letter);
    }
    out
}

/// Where these are that no `\` stands before.
pub fn separators(text: &str, separator: char) -> Vec<usize> {
    let (mut is_escaped, mut found) = (false, Vec::new());
    for (at, letter) in text.char_indices() {
        if !is_escaped && letter == separator {
            found.push(at);
        }
        is_escaped = !is_escaped && letter == '\\';
    }
    found
}

/// What is between them. `None` if the text does not start with one.
pub fn split(text: &str, separator: char) -> Option<Vec<&str>> {
    let found = separators(text, separator);
    if found.first().is_some_and(|first| *first != 0) {
        return None;
    }
    let ends = found.iter().skip(1).copied().chain([text.len()]);
    let starts = found.iter().map(|at| at + separator.len_utf8());
    Some(
        starts
            .zip(ends)
            .map(|(start, end)| &text[start..end])
            .collect(),
    )
}

/// Takes the next key of what is typed: a single letter, or a name such as `<C-a>`.
pub fn next_key<'text>(rest: &mut &'text str) -> Option<&'text str> {
    let is_break = |letter| matches!(letter, '\n' | '\r' | '\u{2028}' | '\u{2029}');
    *rest = rest.trim_start_matches(is_break);
    let first = rest.chars().next()?;
    let end = named(rest).unwrap_or(first.len_utf8());
    let (key, after) = rest.split_at(end);
    *rest = after;
    Some(key)
}

/// How long the name of a key in angle brackets is.
fn named(text: &str) -> Option<usize> {
    let inner = text.strip_prefix('<')?;
    let end = inner.find('>')?;
    let mut parts = inner[..end].rsplit('-');
    let is_name = |name: &str| !name.is_empty() && name.chars().all(is_latin);
    let is_modifier = |name| matches!(name, "C" | "S" | "M" | "A" | "c" | "s" | "m" | "a");
    (parts.next().is_some_and(is_name) && parts.all(is_modifier)).then_some(end + 2)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_are_split() {
        let mut rest = "a<C-x><b<Esc>\n<S-C-Up>é";
        let all: Vec<_> = std::iter::from_fn(|| next_key(&mut rest)).collect();
        assert_eq!(all, ["a", "<C-x>", "<", "b", "<Esc>", "<S-C-Up>", "é"]);
    }
}
