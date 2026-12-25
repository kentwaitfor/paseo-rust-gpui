//! Splits a text that is still being written, so that only its last part has to be read again for each new word.

use std::borrow::Cow;

use super::Stabilizer;
use super::math::blocks;
use crate::characters::is_blank;
use crate::markdown::syntax::{Extensions, Kind, NodeId, Tree, outline};

/// A part of this size doesn't grow anymore. The original counts UTF-16 units.
const PART_LENGTH: usize = 2000;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Split<'t> {
    /// Blocks that look the same whatever comes later. Only the last part can grow.
    pub head: Vec<&'t str>,
    /// The last block, and the line that isn't complete.
    pub tail: &'t str,
}

/// Splits one text again and again while it grows.
#[derive(Clone, Debug)]
pub struct Splitter {
    lines: String,
    /// Where the tail starts.
    boundary: usize,
    part_starts: Vec<usize>,
    /// A definition can make links in all of the text, so then the text has only one part.
    has_definition: bool,
}

impl Default for Splitter {
    fn default() -> Self {
        Self {
            lines: String::new(),
            boundary: 0,
            part_starts: vec![0],
            has_definition: false,
        }
    }
}

impl Splitter {
    pub fn split<'t>(&mut self, text: &'t str) -> Split<'t> {
        self.advance(&text[..text.rfind('\n').map_or(0, |end| end + 1)]);
        if self.boundary == 0 {
            return Split {
                head: Vec::new(),
                tail: text,
            };
        }
        let ends = self.part_starts[1..].iter().chain([&self.boundary]);
        let head = self
            .part_starts
            .iter()
            .zip(ends)
            .map(|(&start, &end)| &text[start..end])
            .collect();
        Split {
            head,
            tail: &text[self.boundary..],
        }
    }

    /// Only a complete line can end a block.
    fn advance(&mut self, lines: &str) {
        if lines == self.lines {
            return;
        }
        if !lines.starts_with(&self.lines) {
            *self = Self::default();
        }
        lines.clone_into(&mut self.lines);
        if self.has_definition {
            return;
        }
        let open = &lines[self.boundary..];
        let tree = outline(
            open,
            Extensions {
                html: true,
                tables: true,
            },
        );
        if contains(&tree, Tree::ROOT, |kind| {
            matches!(kind, Kind::Definition { .. })
        }) {
            self.boundary = 0;
            self.part_starts = vec![0];
            self.has_definition = true;
            return;
        }
        let settled = settled(open, &tree);
        if settled == 0 {
            return;
        }
        let part = &lines[self.part_starts[self.part_starts.len() - 1]..self.boundary];
        if part.encode_utf16().count() >= PART_LENGTH {
            self.part_starts.push(self.boundary);
        }
        self.boundary += settled;
    }
}

/// Whether somebody still writes a text.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Growth {
    Growing,
    #[default]
    Complete,
}

/// Gives the parts of one text that are read for themselves, again and again while it grows. They are shown below each
/// other like the blocks of one text.
#[derive(Clone, Debug, Default)]
pub struct Parts {
    splitter: Splitter,
    stabilizer: Stabilizer,
}

impl Parts {
    pub fn of<'t>(&mut self, text: &'t str, growth: Growth) -> Vec<Cow<'t, str>> {
        if growth == Growth::Complete {
            return vec![text.into()];
        }
        let Split { head, tail } = self.splitter.split(text);
        let tail = self.stabilizer.stabilize(tail);
        let is_shown = head.is_empty() || !is_blank(&tail);
        let mut parts: Vec<_> = head.into_iter().map(Cow::from).collect();
        parts.extend(is_shown.then_some(tail));
        parts
    }
}

fn contains(tree: &Tree, node: NodeId, is_wanted: impl Fn(&Kind) -> bool) -> bool {
    tree.walk(node).any(|node| is_wanted(&tree.get(node).kind))
}

/// Where the blocks end that nothing can change anymore. HTML needs all of the text after it.
fn settled(open: &str, tree: &Tree) -> usize {
    let math = blocks(open);
    let mut settled = 0;
    for pair in tree.get(Tree::ROOT).children.windows(2) {
        if contains(tree, pair[0], |kind| matches!(kind, Kind::Html(_))) {
            break;
        }
        // The tree leaves out the indentation of some blocks, but the next reader needs it.
        let split = open[..tree.get(pair[1]).range.start]
            .rfind('\n')
            .map_or(0, |end| end + 1);
        match math
            .iter()
            .find(|block| split > block.start && block.end.is_none_or(|end| split < end))
        {
            Some(block) if block.end.is_none() => break,
            Some(_) => {}
            None => settled = split,
        }
    }
    settled
}
