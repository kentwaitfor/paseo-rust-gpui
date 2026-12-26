use std::ops::Range;

use crate::Styles;
use crate::lezer::{self, Tree};
use crate::stream::Tokens;

/// Code that is read and can be painted.
pub enum Parsed {
    Tree(Tree),
    Tokens(Tokens),
}

impl Parsed {
    /// Gives `put` the styled stretches of `range`, in order.
    pub fn paint(&self, range: Range<usize>, put: &mut dyn FnMut(Range<usize>, &Styles)) {
        let tokens = match self {
            Parsed::Tree(tree) => return lezer::paint(tree, range, put),
            Parsed::Tokens(tokens) => tokens,
        };
        let first = tokens.partition_point(|(token, _)| token.end <= range.start);
        for (token, kind) in &tokens[first..] {
            if token.start >= range.end {
                break;
            }
            if let Some(style) = kind.style() {
                let part = token.start.max(range.start)..token.end.min(range.end);
                put(part, &style.into());
            }
        }
    }
}
