//! Finds what somebody looks for in a text, as Paseo finds it on its page.

use std::ops::Range;

use super::copy::Spot;
use super::{Kind, Node};
use crate::characters::is_space;

/// What to look for: words with any space between them. Capital and small letters are the same.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Query {
    /// The letters of each word.
    words: Vec<Vec<char>>,
}

impl Query {
    /// Nothing if there is nothing to look for.
    pub fn new(text: &str) -> Option<Self> {
        let words = text.split(is_space).filter(|word| !word.is_empty());
        let words: Vec<_> = words
            .map(|word| word.chars().map(folded).collect())
            .collect();
        (!words.is_empty()).then_some(Self { words })
    }

    /// Where it is in a document. A block ends each match.
    pub fn in_document(&self, document: &Node) -> Vec<Range<Spot>> {
        let mut search = Search {
            query: self,
            leaf: 0,
            pieces: Vec::new(),
            found: Vec::new(),
        };
        search.children(document);
        search.end_group();
        search.found
    }

    /// Where it is in a text without Markdown, in bytes.
    pub fn in_text(&self, text: &str) -> Vec<Range<usize>> {
        let mut found = Vec::new();
        let mut at = 0;
        while let Some(letter) = text[at..].chars().next() {
            match self.length_at(&text[at..]) {
                Some(length) => {
                    found.push(at..at + length);
                    at += length;
                }
                None => at += letter.len_utf8(),
            }
        }
        found
    }

    /// How long the match is that a text starts with.
    fn length_at(&self, text: &str) -> Option<usize> {
        let mut rest = text;
        for (at, word) in self.words.iter().enumerate() {
            if at > 0 {
                let next = rest.trim_start_matches(is_space);
                if next.len() == rest.len() {
                    return None;
                }
                rest = next;
            }
            let mut letters = rest.chars();
            if !word
                .iter()
                .all(|own| letters.next().map(folded) == Some(*own))
            {
                return None;
            }
            rest = letters.as_str();
        }
        Some(text.len() - rest.len())
    }
}

/// The same for a letter in all its forms, if each of them is a single one.
fn folded(letter: char) -> char {
    /// A capital one would make it an `i`, which it is not.
    const DOTLESS: char = 'ı';
    fn single(mut letters: impl Iterator<Item = char>) -> Option<char> {
        letters.next().filter(|_| letters.next().is_none())
    }
    if letter == DOTLESS {
        return letter;
    }
    let large = single(letter.to_uppercase()).unwrap_or(letter);
    single(large.to_lowercase()).unwrap_or(letter)
}

struct Search<'a> {
    query: &'a Query,
    /// The next leaf.
    leaf: usize,
    /// The texts since the last start or end of a block, with their leaves.
    pieces: Vec<(usize, &'a str)>,
    found: Vec<Range<Spot>>,
}

impl<'a> Search<'a> {
    fn children(&mut self, node: &'a Node) {
        for (at, child) in node.holding_leaves().iter().enumerate() {
            // The original's page has no paragraph at the start of an item.
            let is_in_item = at == 0
                && matches!(node.kind, Kind::Item { .. })
                && matches!(child.kind, Kind::Paragraph { .. });
            self.node(child, is_in_item);
        }
    }

    fn node(&mut self, node: &'a Node, is_in_item: bool) {
        let is_group = !is_in_item && is_group(&node.kind);
        if is_group {
            self.end_group();
        }
        if node.is_leaf() {
            let text = match &node.kind {
                Kind::Text(text) => Some(text.as_str()),
                Kind::SoftBreak => Some(" "),
                Kind::Admonition(kind) => Some(kind.title()),
                _ => None,
            };
            self.pieces.extend(text.map(|text| (self.leaf, text)));
            self.leaf += 1;
        }
        self.children(node);
        if is_group {
            self.end_group();
        }
    }

    fn end_group(&mut self) {
        let pieces = std::mem::take(&mut self.pieces);
        let whole: String = pieces.iter().map(|(_, text)| *text).collect();
        for found in self.query.in_text(&whole) {
            let start = spot(&pieces, |end| found.start < end, found.start);
            let end = spot(&pieces, |end| found.end <= end, found.end);
            self.found
                .extend(start.zip(end).map(|(start, end)| start..end));
        }
    }
}

/// The place `at` in the first piece whose end is the wanted one.
fn spot(pieces: &[(usize, &str)], is_wanted: impl Fn(usize) -> bool, at: usize) -> Option<Spot> {
    let mut start = 0;
    pieces.iter().find_map(|(leaf, text)| {
        let end = start + text.len();
        let spot = Spot {
            leaf: *leaf,
            at: at.saturating_sub(start),
        };
        start = end;
        is_wanted(end).then_some(spot)
    })
}

/// Whether a match can't go on into it, or out of it.
fn is_group(kind: &Kind) -> bool {
    matches!(
        kind,
        Kind::Paragraph { .. }
            | Kind::Heading { .. }
            | Kind::Item { .. }
            | Kind::Code { .. }
            | Kind::Cell { .. }
            | Kind::DisplayMath
            | Kind::Admonition(_)
    )
}
