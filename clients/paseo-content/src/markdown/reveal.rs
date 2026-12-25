//! Shows a growing text at an even pace. It arrives in lumps, and they would be seen if each was shown at once.

use std::time::Duration;

use icu_segmenter::GraphemeClusterSegmenter;

use super::prepare::Growth;
use super::syntax::{Extensions, Kind, NodeId, Tree, outline};

/// How long it takes to show what has arrived. More text comes faster, and not later.
const HORIZON: f64 = 150.;
/// Also on displays that are faster.
const FRAME: f64 = 1000. / 60.;
/// A longer wait counts as this one.
const LONGEST: f64 = 250.;

/// A text, and how much of it is shown. What it starts with is shown at once.
#[derive(Clone, Debug)]
pub struct Reveal {
    text: String,
    growth: Growth,
    /// In UTF-16 units, as the original counts.
    length: usize,
    shown: usize,
    /// In milliseconds.
    last_frame: Option<f64>,
}

impl Reveal {
    pub fn new(text: &str) -> Self {
        let length = units(text);
        Self {
            text: text.to_owned(),
            growth: Growth::Complete,
            length,
            shown: length,
            last_frame: None,
        }
    }

    /// Gives it more text. A complete text is shown at once.
    pub fn set_text(&mut self, text: &str, growth: Growth) {
        if self.text == text && self.growth == growth {
            return;
        }
        text.clone_into(&mut self.text);
        self.growth = growth;
        self.length = units(text);
        self.shown = match growth {
            Growth::Growing => self.shown.min(self.length),
            Growth::Complete => self.length,
        };
        if self.is_settled() {
            self.last_frame = None;
        }
    }

    pub fn text(&self) -> &str {
        &self.text
    }

    /// Whether everything is shown that has arrived.
    pub fn is_settled(&self) -> bool {
        self.shown == self.length
    }

    /// Shows a little more. `now` is the time since any moment that stays the same.
    pub fn advance(&mut self, now: Duration) {
        let now = now.as_nanos() as f64 / 1e6;
        let elapsed = self.last_frame.map_or(FRAME, |last| now - last);
        if elapsed < FRAME {
            return;
        }
        self.last_frame = Some(now - elapsed % FRAME);
        self.shown += step(self.length - self.shown, elapsed);
    }

    /// The part that is shown now.
    pub fn shown(&self) -> &str {
        if self.growth == Growth::Complete {
            return &self.text;
        }
        let shown = if self.is_settled() {
            without_half_character(&self.text)
        } else {
            &self.text[..self.boundary()]
        };
        without_half_fence(shown)
    }

    /// Where the character starts that is shown only in part.
    fn boundary(&self) -> usize {
        let mut left = self.shown;
        let at = self.text.char_indices().find(|(_, c)| {
            let is_reached = left < c.len_utf16();
            left = left.saturating_sub(c.len_utf16());
            is_reached
        });
        let at = at.map_or(self.text.len(), |(at, _)| at);
        // A character never goes past the end of a line.
        let line = self.text[..at].rfind('\n').map_or(0, |end| end + 1);
        let text = &self.text[line..];
        GraphemeClusterSegmenter::new()
            .segment_str(text)
            .take_while(|start| line + start <= at)
            .last()
            .map_or(line, |start| line + start)
    }
}

fn units(text: &str) -> usize {
    text.encode_utf16().count()
}

fn step(backlog: usize, elapsed: f64) -> usize {
    let elapsed = elapsed.min(LONGEST);
    if elapsed >= HORIZON {
        return backlog;
    }
    let step = (backlog as f64 * elapsed / HORIZON).ceil() as usize;
    step.max(1).min(backlog)
}

/// Without the end of a character that certainly goes on.
fn without_half_character(text: &str) -> &str {
    const JOINER: char = '\u{200d}';
    if let Some(text) = text.strip_suffix(JOINER) {
        return text;
    }
    // A flag has two of these.
    let is_half_flag = |c: &char| ('\u{1f1e6}'..='\u{1f1ff}').contains(c);
    let halves = text.chars().rev().take_while(is_half_flag).count();
    let end = if halves % 2 == 1 { 4 } else { 0 };
    &text[..text.len() - end]
}

/// Without a last line that will probably end the code that it is in. Until then it would be a line of the code.
fn without_half_fence(text: &str) -> &str {
    let Some(before) = text.rfind('\n') else {
        return text;
    };
    let start = before + 1;
    let Some((mark, count)) = fence(&text[start..]) else {
        return text;
    };
    let is_all = text[start..].trim_start_matches(' ').len() == count;
    if !is_all {
        return text;
    }
    // The original counts only these, but its reader also counts a `\r` alone.
    let last = text.matches('\n').count();
    let line = |at: usize| {
        let ends = text[..at].matches(['\n', '\r']).count();
        ends - text[..at].matches("\r\n").count()
    };
    let extensions = Extensions {
        html: false,
        tables: true,
    };
    let tree = outline(text, extensions);
    let is_open = |node: NodeId| {
        let node = tree.get(node);
        let range = &node.range;
        matches!(node.kind, Kind::Code(_))
            && line(range.start) < last
            && line(range.end) == last
            // The next line is outside of the list or quote that it is in.
            && !text[..range.end].ends_with(['\n', '\r'])
            && fence(&text[range.start..]).is_some_and(|(of, length)| of == mark && count < length)
    };
    if tree.walk(Tree::ROOT).any(is_open) {
        &text[..start]
    } else {
        text
    }
}

/// The mark of a fence, and how many of them a line starts with.
fn fence(line: &str) -> Option<(char, usize)> {
    let text = line.trim_start_matches(' ');
    let mark = text
        .chars()
        .next()
        .filter(|mark| matches!(mark, '`' | '~'))?;
    let count = text.chars().take_while(|c| *c == mark).count();
    (line.len() - text.len() <= 3).then_some((mark, count))
}

#[cfg(test)]
mod tests {
    use super::*;

    const FRAMES: Duration = Duration::from_millis(17);

    #[test]
    fn a_lump_is_shown_bit_by_bit() {
        let mut reveal = Reveal::new("Some");
        assert_eq!(reveal.shown(), "Some");
        reveal.set_text("Some text that came at once", Growth::Growing);
        assert_eq!(reveal.shown(), "Some");
        let mut last = 0;
        let mut frames = 0;
        while !reveal.is_settled() {
            frames += 1;
            reveal.advance(FRAMES * frames);
            let shown = reveal.shown().len();
            assert!(
                last < shown && shown <= last.max(4) + 3,
                "{shown} in {frames}"
            );
            last = shown;
        }
        assert!(frames > 5);
        assert_eq!(reveal.shown(), reveal.text());
    }

    #[test]
    fn nothing_waits_after_the_end() {
        let mut reveal = Reveal::new("");
        reveal.set_text("Some text\n`", Growth::Growing);
        reveal.set_text("Some text\n`", Growth::Complete);
        assert!(reveal.is_settled());
        assert_eq!(reveal.shown(), "Some text\n`");
    }

    #[test]
    fn half_of_a_flag_or_of_the_end_of_code_waits() {
        for (text, shown) in [
            ("a\u{1f1ef}", "a"),
            ("a\u{1f1ef}\u{1f1f5}", "a\u{1f1ef}\u{1f1f5}"),
            ("\u{1f468}\u{200d}", "\u{1f468}"),
            ("```\na\n``", "```\na\n"),
            ("- ```\n  a\n  ``", "- ```\n  a\n"),
            ("- ```\n  a\n``", "- ```\n  a\n``"),
            ("a\n``", "a\n``"),
        ] {
            let mut reveal = Reveal::new(text);
            reveal.set_text(text, Growth::Growing);
            assert_eq!(reveal.shown(), shown, "{text}");
        }
    }
}
