//! What a place in code is part of.

use std::ops::Range;

use super::brackets::Kind;
use super::{Structure, Syntax};
use crate::lezer::Side;
use crate::stream;

/// What an editor has to tell from code.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Part {
    Comment,
    Text,
    Other,
}

/// Something between two tags.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Element {
    pub open: Range<usize>,
    pub close: Range<usize>,
}

impl Syntax {
    /// What goes on at both sides of a place.
    pub fn part(&self, place: usize) -> Part {
        let at = self.code.unit(place);
        let mut kind = self.kind(at, Side::Around);
        if matches!(kind, Kind::Token(None)) {
            // Tokens of the same kind that are next to each other are one in the original.
            let before = self.kind(at, Side::Before);
            if before == self.kind(at, Side::After) {
                kind = before;
            }
        }
        match kind {
            Kind::Part(node) => {
                let name = node.name.to_ascii_lowercase();
                if name.contains("comment") {
                    Part::Comment
                } else if name.contains("string") {
                    Part::Text
                } else {
                    Part::Other
                }
            }
            Kind::Token(Some(stream::Kind::Comment)) => Part::Comment,
            Kind::Token(Some(stream::Kind::String | stream::Kind::SpecialString)) => Part::Text,
            Kind::Plain | Kind::Token(_) => Part::Other,
        }
    }

    /// The innermost element around a place that has both of its tags.
    pub fn element(&self, place: usize) -> Option<Element> {
        let Structure::Tree(nodes) = &self.structure else {
            return None;
        };
        let mut at = self.code.unit(place);
        if self.code.0.get(at) == Some(&u16::from(b'<')) {
            at += 1;
        }
        let inner = nodes.innermost(at, Side::Around);
        std::iter::once(inner)
            .chain(nodes.parents(inner))
            .find_map(|part| {
                let mut children = nodes.children(part);
                let open = children.next()?;
                let close = children.last()?;
                let has_tags =
                    nodes.kind(open).name == "OpenTag" && nodes.kind(close).name == "CloseTag";
                has_tags.then(|| Element {
                    open: self.code.places(nodes.range(open)),
                    close: self.code.places(nodes.range(close)),
                })
            })
    }
}
