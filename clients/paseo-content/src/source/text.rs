//! A text and its lines.

use std::ops::Range;
use std::sync::Arc;

/// Lines end where they do in CodeMirror: at a line feed, a carriage return, or both together.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Text {
    whole: Arc<str>,
    /// Where each line starts. There is always one.
    starts: Vec<usize>,
}

impl Text {
    pub fn new(whole: Arc<str>) -> Self {
        let bytes = whole.as_bytes();
        let mut starts = vec![0];
        for (at, byte) in bytes.iter().enumerate() {
            let ends = match byte {
                b'\n' => true,
                b'\r' => bytes.get(at + 1) != Some(&b'\n'),
                _ => false,
            };
            if ends {
                starts.push(at + 1);
            }
        }
        Self { whole, starts }
    }

    pub fn whole(&self) -> &str {
        &self.whole
    }

    pub fn line_count(&self) -> usize {
        self.starts.len()
    }

    /// Which part of the text a line is, without its break.
    pub fn range(&self, line: usize) -> Range<usize> {
        let start = self.starts[line];
        let Some(next) = self.starts.get(line + 1) else {
            return start..self.whole.len();
        };
        let line = &self.whole[start..*next];
        start..start + line.trim_end_matches(['\n', '\r']).len()
    }

    pub fn line(&self, line: usize) -> &str {
        &self.whole[self.range(line)]
    }

    /// The line that a place in the text is in.
    pub fn line_at(&self, place: usize) -> usize {
        self.starts.partition_point(|start| *start <= place) - 1
    }

    /// Where the line starts after this one, or the text ends.
    pub fn next_start(&self, line: usize) -> usize {
        let next = self.starts.get(line + 1);
        next.copied().unwrap_or(self.whole.len())
    }

    /// A part of the text as it is copied, with plain line breaks.
    pub fn copied(&self, part: Range<usize>) -> String {
        self.whole[part].replace("\r\n", "\n").replace('\r', "\n")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lines_end_at_every_kind_of_break() {
        let text = Text::new("one\r\ntwo\rthree\n\nfive\n".into());
        let lines: Vec<_> = (0..text.line_count()).map(|at| text.line(at)).collect();
        assert_eq!(lines, ["one", "two", "three", "", "five", ""]);
        assert_eq!(text.line_at(0), 0);
        assert_eq!(text.line_at(5), 1);
        assert_eq!(text.line_at(text.whole().len()), 5);
        assert_eq!(text.copied(0..9), "one\ntwo\n");
        assert_eq!(Text::new("".into()).line_count(), 1);
    }
}
