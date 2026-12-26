//! Mermaid diagrams in a text: which may be drawn, when, and what is shown until then.

mod preview;
mod queue;
mod recent;
mod safety;

pub use preview::{Drawn, Input, Outcome, Phase, Preview, Request, Revision, Scheme, State};
pub use queue::Queue;
pub use recent::Recent;
pub use safety::is_safe;

use crate::markdown::{Kind, Node};

/// Whether a block of code is a diagram.
pub fn is_diagram(kind: &Kind) -> bool {
    matches!(kind, Kind::Code { language: Some(language), .. } if named(language))
}

fn named(language: &str) -> bool {
    let first = language.split_whitespace().next();
    first.is_some_and(|name| name.eq_ignore_ascii_case("mermaid"))
}

/// The sources of all diagrams, in the order of the text.
pub fn sources(node: &Node) -> Vec<String> {
    fn find(node: &Node, found: &mut Vec<String>) {
        if is_diagram(&node.kind) {
            let code = node.text();
            let shown = code.strip_suffix('\n').unwrap_or(&code);
            found.push(shown.to_owned());
        }
        for child in &node.children {
            find(child, found);
        }
    }
    let mut found = Vec::new();
    find(node, &mut found);
    found
}
