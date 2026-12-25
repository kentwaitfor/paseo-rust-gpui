//! How the program of a terminal ended, and what it said last.

use std::collections::VecDeque;
use std::os::unix::process::ExitStatusExt;
use std::process::ExitStatus;

use paseo_screen::{Lines, output_lines};
use serde::{Deserialize, Serialize};

use crate::title::is_space;

/// The most lines to keep of what it said last.
const LINES: usize = 12;
/// How much output to keep for when the screen is empty at the end, in UTF-16 units.
const RECENT: usize = 16_000;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Exit {
    /// `None` if the terminal was closed before its program ended. As in Paseo, it is 0 if a signal
    /// ended the program.
    pub code: Option<i32>,
    pub signal: Option<i32>,
    pub last_lines: Vec<String>,
}

impl Exit {
    pub fn new(status: Option<ExitStatus>, screen: &impl Lines, recent: &Recent) -> Self {
        let mut last_lines = output_lines(screen);
        if last_lines.is_empty() {
            last_lines = recent.lines();
        }
        last_lines.drain(..last_lines.len().saturating_sub(LINES));
        Self {
            code: status.map(|status| status.code().unwrap_or(0)),
            signal: status.and_then(|status| status.signal()),
            last_lines,
        }
    }
}

/// The end of the output.
#[derive(Debug, Default)]
pub struct Recent {
    parts: VecDeque<(String, usize)>,
    length: usize,
}

impl Recent {
    pub fn add(&mut self, text: &str) {
        let length = text.encode_utf16().count();
        self.parts.push_back((text.to_owned(), length));
        self.length += length;
        while let Some((_, first)) = self.parts.front()
            && self.length - first >= RECENT
        {
            self.length -= first;
            self.parts.pop_front();
        }
    }

    fn lines(&self) -> Vec<String> {
        let all: String = self.parts.iter().map(|(text, _)| text.as_str()).collect();
        let mut length = 0;
        let kept = all.char_indices().rev().take_while(|(_, letter)| {
            length += letter.len_utf16();
            length <= RECENT
        });
        let start = kept.last().map_or(0, |(at, _)| at);
        let text = without_codes(&all[start..])
            .replace("\r\n", "\n")
            .replace('\r', "\n");
        let lines: Vec<&str> = text
            .split('\n')
            .map(|line| line.trim_end_matches(is_space))
            .collect();
        let written = |line: &&str| !line.trim_matches(is_space).is_empty();
        let start = lines.iter().position(written).unwrap_or(lines.len());
        let end = lines
            .iter()
            .rposition(written)
            .map_or(start, |last| last + 1);
        lines[start..end]
            .iter()
            .map(|line| (*line).to_owned())
            .collect()
    }
}

/// Removes escape codes as Paseo does, which leaves the text of titles and links.
fn without_codes(text: &str) -> String {
    let mut plain = String::with_capacity(text.len());
    let mut rest = text;
    while let Some((before, after)) = rest.split_once('\x1b') {
        plain.push_str(before);
        rest = after;
        match after.bytes().next() {
            Some(b'@'..=b'Z' | b'\\'..=b'_') => rest = &after[1..],
            Some(b'[') => {
                let code = after[1..].trim_start_matches(|c| matches!(c, '0'..='?'));
                let code = code.trim_start_matches(|c| matches!(c, ' '..='/'));
                match code.bytes().next() {
                    Some(b'@'..=b'~') => rest = &code[1..],
                    _ => plain.push('\x1b'),
                }
            }
            _ => plain.push('\x1b'),
        }
    }
    plain + rest
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_codes_go_and_the_text_stays() {
        let text = "\x1b[1;31mred\x1b[0m \x1bMup \x1b]2;title\x07 \x1b(B \x1b[1é \x1b[ q\x1b";
        assert_eq!(
            without_codes(text),
            "red up 2;title\x07 \x1b(B \x1b[1é \x1b"
        );
    }

    #[test]
    fn only_the_end_of_long_output_is_kept() {
        let mut recent = Recent::default();
        recent.add("\r\n first \r\n\rlast\t\n \n");
        assert_eq!(recent.lines(), [" first", "", "last"]);
        for number in 0..5_000 {
            recent.add(&format!("line {number}\n"));
        }
        assert!(recent.length < RECENT + 20);
        assert_eq!(recent.lines().last().unwrap(), "line 4999");
        recent.add(&"🙂".repeat(RECENT));
        assert_eq!(recent.parts.len(), 1);
        assert_eq!(recent.lines(), ["🙂".repeat(RECENT / 2)]);
    }
}
