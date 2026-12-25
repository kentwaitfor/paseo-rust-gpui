//! Makes links of addresses and file names in a text that has been read.

use std::collections::HashSet;

use super::{Kind, Node};
use crate::{characters::is_space, links::Finder};

/// What becomes a link although nobody wrote it as one.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Recognition {
    pub finder: Finder,
    /// The files and commands that are links when they are code.
    pub code: HashSet<String>,
}

impl Recognition {
    pub fn apply(&self, document: &mut Node) {
        let mut children = Vec::with_capacity(document.children.len());
        for mut child in std::mem::take(&mut document.children) {
            match &child.kind {
                Kind::Link(_) | Kind::Code { .. } | Kind::Image(_) | Kind::Video { .. } => {
                    children.push(child)
                }
                Kind::InlineMath | Kind::DisplayMath => children.push(child),
                Kind::InlineCode => {
                    let code = child.text();
                    children.push(if self.is_link(&code) {
                        found(code, child)
                    } else {
                        child
                    });
                }
                Kind::Text(text) => self.split(text, &mut children),
                _ => {
                    self.apply(&mut child);
                    children.push(child);
                }
            }
        }
        document.children = children;
    }

    fn is_link(&self, code: &str) -> bool {
        let address = |scheme| {
            code.strip_prefix(scheme).is_some_and(|rest| {
                !rest.is_empty() && !rest.contains(|c| is_space(c) || matches!(c, '<' | '>'))
            })
        };
        address("https://")
            || !self.finder.is_https_only && address("http://")
            || self.code.contains(code)
    }

    fn split(&self, text: &str, into: &mut Vec<Node>) {
        let piece = |text: &str| Node::new(Kind::Text(text.to_owned()));
        let mut done = 0;
        for link in self.finder.find(text) {
            if link.start > done {
                into.push(piece(&text[done..link.start]));
            }
            done = link.end;
            into.push(found(text[link.clone()].to_owned(), piece(&text[link])));
        }
        if done < text.len() || text.is_empty() {
            into.push(piece(&text[done..]));
        }
    }
}

fn found(link: String, child: Node) -> Node {
    Node {
        kind: Kind::FoundLink(link),
        children: vec![child],
    }
}
