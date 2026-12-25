//! Lines as plain text.

use crate::cell::Content;
use crate::engine::Lines;

/// One line without the blank cells at its end. Spaces that a program wrote there stay.
pub fn line_text(lines: &impl Lines, line: usize) -> String {
    let mut text = String::new();
    let mut end = 0;
    let mut next = 0;
    while next < lines.columns() {
        let column = next;
        let content = lines.cell(line, column).content;
        // Without wrapping, text can be written over the second half of a wide character. xterm.js
        // skips it here.
        next += if content == Content::Wide { 2 } else { 1 };
        match content {
            Content::Rest => {}
            Content::Blank => text.push(' '),
            Content::Narrow | Content::Wide => {
                lines.push_text(line, column, &mut text);
                end = text.len();
            }
        }
    }
    text.truncate(end);
    text
}

/// The text as it was before it was cut into rows, without the blank lines around it.
pub fn output_lines(lines: &impl Lines) -> Vec<String> {
    let mut output: Vec<String> = vec![];
    for line in 0..lines.count() {
        let text = line_text(lines, line);
        match output.last_mut() {
            Some(last) if lines.continues(line) => last.push_str(&text),
            _ => output.push(text),
        }
    }
    let written = |text: &String| !text.trim().is_empty();
    let end = output.iter().rposition(written).map_or(0, |last| last + 1);
    output.truncate(end);
    let start = output.iter().position(written).unwrap_or(0);
    output.split_off(start)
}
