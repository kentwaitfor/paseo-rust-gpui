//! Makes Markdown again of what somebody selected in a text.
//!
//! It follows what Paseo does in a browser, where the selected part of the page is taken out, loses the marks that were
//! not selected completely, and is written with Turndown.

mod page;
mod select;
mod write;

use std::ops::Range;

use super::Node;
use page::Page;

/// A place in a document: a leaf, in the order of the text, and how many bytes into it. See [`Node::is_leaf`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub struct Spot {
    pub leaf: usize,
    pub at: usize,
}

pub fn count_leaves(node: &Node) -> usize {
    let below = if node.has_more_leaves() {
        node.children.iter().map(count_leaves).sum()
    } else {
        0
    };
    usize::from(node.is_leaf()) + below
}

/// What to copy when this part of a document is selected. Nothing if there is nothing in it.
pub fn selection(document: &Node, range: Range<Spot>) -> Option<String> {
    let mut page = Page::of(document);
    if !page.shows_something(range.clone()) {
        return None;
    }
    if let Some(code) = page.selected_code(&range) {
        return Some(code);
    }
    let parts = page.select(&range);
    written(page.with(parts))
}

/// What to copy of everything in a quote, without the quote's own marks.
pub fn contents(node: &Node) -> Option<String> {
    let mut page = Page::of_contents(node);
    let parts = page.whole();
    written(page.with(parts))
}

fn written(page: Page) -> Option<String> {
    let text = write::write(page);
    let text = crate::characters::trim(&text);
    (!text.is_empty()).then(|| text.to_owned())
}
