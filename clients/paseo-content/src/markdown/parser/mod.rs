//! A translation of md4c and of what Paseo's reader makes from its results.

mod blocks;
mod html;
mod inlines;
mod lines;
mod links;
mod tables;
mod text;
pub mod tree;
#[rustfmt::skip]
mod unicode;

use tree::{Builder, Kind, Node};

/// What a line break inside a paragraph is.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Breaks {
    /// A space, unless the line ends with two spaces or a backslash.
    #[default]
    Soft,
    /// Always a new line.
    Hard,
}

/// Reads a markdown source. The text ends at the first zero in it.
pub fn parse(source: &str, breaks: Breaks) -> Node {
    let text = source.as_bytes();
    let end = text.iter().position(|c| *c == 0).unwrap_or(text.len());
    let text = &text[..end];
    let (blocks, definitions) = lines::blocks(text);
    let mut builder = Builder::new();
    let mut spans = inlines::Inlines::new(text, breaks, definitions);
    blocks::write(text, &blocks, &mut spans, &mut builder);
    builder.finish()
}

impl Node {
    /// A document with nothing in it.
    pub fn empty() -> Self {
        Self::new(Kind::Document)
    }
}
