//! Where the parts of a markdown text are in its source.
//!
//! Before Paseo's clients read a text to show it, they change some of it, and split it while it is being written. For
//! that they read it with micromark, a second reader, which tells them where everything is. This follows micromark
//! step by step, because it differs from the reader that shows the text, and both have errors of their own.

mod attention;
mod autolink;
mod characters;
mod code;
mod code_block;
mod code_text;
mod constructs;
mod content;
mod definition;
mod document;
mod entities;
mod flow;
mod heading;
mod html_block;
mod html_text;
mod inside;
mod label;
mod references;
mod table;
mod text;
mod token;
mod tokenizer;
mod tree;

pub use code::is_punctuation;
pub use references::{decode, decode_attribute, decode_reference};
pub use tree::{Kind, Node, NodeId, Target, Tree};

/// What to read besides plain CommonMark.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Extensions {
    /// Without it, HTML is text.
    pub html: bool,
    pub tables: bool,
}

pub fn outline(source: &str, extensions: Extensions) -> Tree {
    let shared = tokenizer::Shared::new(extensions);
    let document = tokenizer::Tokenizer::new(
        &shared,
        None,
        token::Point {
            index: 0,
            line: 1,
            column: 1,
            offset: 0,
        },
    );
    document.write(&code::codes(source));
    let mut events = document.events.take();
    inside::resolve_fully(&mut events, &shared);
    tree::build(events, &shared)
}
