//! What a command writes, cut to a size that clients can show.

use std::fmt::{self, Display};

/// The most that clients get of one command, in bytes.
const MOST: usize = 64 * 1024;
const CUT: &str = "\n...<output truncated in the middle>...\n";
/// What stays of a longer text at each end.
const TAIL: usize = (MOST - CUT.len()).div_ceil(2);
const HEAD: usize = MOST - CUT.len() - TAIL;
/// How much of the errors stays, in the units in which JavaScript counts.
const ERRORS: usize = 64 * 1024;

/// The beginning and the end of what a command wrote.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Log {
    head: String,
    /// `None` as long as everything fits into the head.
    tail: Option<String>,
}

impl Log {
    pub(super) fn write(&mut self, text: &str) {
        if let Some(tail) = &mut self.tail {
            tail.push_str(text);
            *tail = last(tail, TAIL);
            return;
        }
        self.head.push_str(text);
        if self.head.len() > MOST {
            self.tail = Some(last(&self.head, TAIL));
            self.head = String::from_utf8_lossy(&self.head.as_bytes()[..HEAD]).into_owned();
        }
    }

    /// The text as a terminal would show it, and whether something is missing in the middle.
    pub fn shown(&self) -> (String, bool) {
        match &self.tail {
            None => (shown(&self.head), false),
            Some(tail) => (shown(&format!("{}{CUT}{tail}", self.head)), true),
        }
    }
}

/// The last bytes of a text. A character that is cut becomes a sign for that, as in Paseo.
fn last(text: &str, most: usize) -> String {
    let start = text.len().saturating_sub(most);
    String::from_utf8_lossy(&text.as_bytes()[start..]).into_owned()
}

/// The end of a long text, where a command that fails says why.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct End {
    text: String,
    /// The length of `text`, and of everything that was written.
    kept: usize,
    written: usize,
}

impl End {
    pub(super) fn write(&mut self, text: &str) {
        let length = text.encode_utf16().count();
        self.text.push_str(text);
        self.kept += length;
        self.written += length;
        // Not every time, because this copies everything.
        if self.kept > ERRORS * 2 {
            let (end, kept) = self.end();
            (self.text, self.kept) = (end.to_owned(), kept);
        }
    }

    /// The part that people see, and its length.
    fn end(&self) -> (&str, usize) {
        let mut kept = 0;
        let mut start = self.text.len();
        for (index, one) in self.text.char_indices().rev() {
            if kept + one.len_utf16() > ERRORS {
                break;
            }
            kept += one.len_utf16();
            start = index;
        }
        (&self.text[start..], kept)
    }
}

impl Display for End {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let (end, kept) = self.end();
        let missing = self.written - kept;
        if missing > 0 {
            writeln!(f, "...<{missing} earlier characters omitted>...")?;
        }
        f.write_str(end)
    }
}

/// What is left on the screen after a program went back to the start of a line and wrote over it.
pub fn shown(text: &str) -> String {
    if !text.contains('\r') {
        return text.to_owned();
    }
    let mut all = String::with_capacity(text.len());
    let mut line: Vec<char> = vec![];
    let mut at = 0;
    let mut rest = text.chars().peekable();
    while let Some(one) = rest.next() {
        match one {
            '\r' if rest.peek() != Some(&'\n') => at = 0,
            // The end of the line follows.
            '\r' => {}
            '\n' => {
                all.extend(line.drain(..));
                all.push('\n');
                at = 0;
            }
            _ => {
                match line.get_mut(at) {
                    Some(old) => *old = one,
                    None => line.push(one),
                }
                at += 1;
            }
        }
    }
    all.extend(line);
    all
}

/// Without the codes that color a terminal, move its cursor or name it.
pub fn without_codes(text: &str) -> String {
    let mut plain = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(start) = rest.find(can_begin) {
        plain.push_str(&rest[..start]);
        rest = &rest[start..];
        let length = code(rest).unwrap_or_else(|| {
            let first = rest.chars().next().map_or(0, char::len_utf8);
            plain.push_str(&rest[..first]);
            first
        });
        rest = &rest[length..];
    }
    plain.push_str(rest);
    plain
}

const ESCAPE: char = '\u{1b}';

fn can_begin(one: char) -> bool {
    matches!(one, ESCAPE | '\u{90}'..='\u{9f}')
}

/// The length of the code at the start of a text. These are the codes that Paseo takes out.
fn code(text: &str) -> Option<usize> {
    palette(text)
        .or_else(|| title(text))
        .or_else(|| control(text))
        .or_else(|| sequence(text))
        .or_else(|| escape(text))
}

/// A color of the Linux console. It has no end of its own.
fn palette(text: &str) -> Option<usize> {
    let rest = text.strip_prefix("\u{1b}]")?;
    let digits = |rest: &str| {
        let digits = rest.as_bytes().get(..7)?;
        digits.iter().all(u8::is_ascii_hexdigit).then_some(7)
    };
    let own = match rest.strip_prefix('P') {
        Some(rest) => 1 + digits(rest)?,
        None => rest.strip_prefix('R').map(|_| 1)?,
    };
    let after = &rest[own..];
    let length = text.len() - after.len();
    Some(length + end_of_title(after).unwrap_or(0))
}

fn end_of_title(text: &str) -> Option<usize> {
    text.strip_prefix('\u{7}').map(|_| 1).or(end(text))
}

fn end(text: &str) -> Option<usize> {
    let ends = ["\u{1b}\\", "\u{9c}"].into_iter();
    ends.filter(|end| text.starts_with(end))
        .map(str::len)
        .next()
}

/// Nothing that belongs to a longer code goes on after these.
fn stops(one: char) -> bool {
    matches!(one, '\u{18}' | '\u{1a}' | ESCAPE | '\u{80}'..='\u{9f}')
}

fn title(text: &str) -> Option<usize> {
    let rest = text.strip_prefix("\u{1b}]");
    let rest = rest.or_else(|| text.strip_prefix('\u{9d}'))?;
    let after = &rest[rest.find(|one| one == '\u{7}' || stops(one))?..];
    Some(text.len() - after.len() + end_of_title(after)?)
}

fn control(text: &str) -> Option<usize> {
    let mut all = text.chars();
    match all.next()? {
        ESCAPE => all.next().filter(|one| "PX^_k".contains(*one))?,
        one => Some(one).filter(|one| "\u{90}\u{98}\u{9e}\u{9f}".contains(*one))?,
    };
    let rest = all.as_str();
    let after = &rest[rest.find(stops)?..];
    Some(text.len() - after.len() + end(after)?)
}

fn sequence(text: &str) -> Option<usize> {
    let rest = text.strip_prefix("\u{1b}[");
    let rest = rest.or_else(|| text.strip_prefix('\u{9b}'))?;
    let after = rest.trim_start_matches(|one| matches!(one, '0'..='?'));
    let after = after.trim_start_matches(|one| matches!(one, ' '..='/'));
    after
        .starts_with(|one| matches!(one, '@'..='~'))
        .then(|| text.len() - after.len() + 1)
}

fn escape(text: &str) -> Option<usize> {
    let rest = text.strip_prefix(ESCAPE)?;
    let after = rest.trim_start_matches(|one| matches!(one, ' '..='/'));
    let is_long = after.len() < rest.len();
    let ends = |one: char| match is_long {
        true => matches!(one, '0'..='~'),
        false => {
            one.is_ascii_digit()
                || matches!(one, 'A'..='P' | 'R'..='T' | 'Z' | 'c' | 'f'..='o' | 'q'..='u' | 'y')
                || "=><~|}".contains(one)
        }
    };
    after
        .starts_with(ends)
        .then(|| text.len() - after.len() + 1)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_line_that_is_written_again_shows_its_last_form() {
        for (text, expected) in [
            ("a\r\nb\n", "a\nb\n"),
            ("10%\r100%\ndone", "100%\ndone"),
            ("loading\rok", "okading"),
            ("a\r", "a"),
        ] {
            assert_eq!(shown(text), expected);
        }
    }

    #[test]
    fn only_whole_codes_are_taken_out() {
        for (text, expected) in [
            ("\u{1b}[1;31mred\u{1b}[0m", "red"),
            ("\u{1b}]0;a title\u{7}text", "text"),
            (
                "\u{1b}]8;;https://example.com\u{1b}\\link\u{1b}]8;;\u{1b}\\",
                "link",
            ),
            ("\u{1b}]P1234567x\u{1b}]Ry", "xy"),
            ("\u{1b}Pq#0\u{1b}\\x", "x"),
            ("\u{1b}(Ba\u{1b}7b\u{1b}Mc", "abc"),
            ("\u{9b}2Kclear é\u{85}", "clear é\u{85}"),
            ("\u{1b}[?25", "\u{1b}[?25"),
            ("\u{1b}é", "\u{1b}é"),
        ] {
            assert_eq!(without_codes(text), expected, "{text:?}");
        }
    }

    #[test]
    fn a_long_text_loses_its_middle() {
        let mut log = Log::default();
        log.write(&"a".repeat(MOST));
        assert_eq!(log.shown(), ("a".repeat(MOST), false));
        log.write("é");
        log.write("b");
        let (text, is_cut) = log.shown();
        assert!(is_cut && text.ends_with("aéb") && text.contains(CUT));
        assert_eq!(text.len(), MOST);
    }

    #[test]
    fn long_errors_only_keep_their_end() {
        let mut end = End::default();
        end.write("abc");
        assert_eq!(end.to_string(), "abc");
        for _ in 0..3 {
            end.write(&"x".repeat(ERRORS));
        }
        end.write("end");
        let text = end.to_string();
        let first = format!("...<{} earlier characters omitted>...\nx", 2 * ERRORS + 6);
        assert!(
            text.starts_with(&first) && text.ends_with("xend"),
            "{}",
            &text[..60]
        );
    }
}
