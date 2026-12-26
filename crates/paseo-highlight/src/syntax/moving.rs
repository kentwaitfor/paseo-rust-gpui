//! Where the keys go that move and select by the parts of the code.

use std::iter;
use std::ops::Range;

use super::{Structure, Syntax, is_space};
use crate::lezer::{Index, Nodes, Side};
use crate::stream::Tokens;

impl Syntax {
    /// The other end of the brackets beside a place. If the other one is missing, it is what is there instead.
    pub fn across_brackets(&self, place: usize) -> Option<usize> {
        let at = self.code.unit(place);
        let found = [
            (Some(at), false),
            (Some(at), true),
            (at.checked_sub(1), true),
            ((at < self.code.len()).then_some(at + 1), false),
        ];
        let mut found = found.into_iter().filter_map(|(at, is_ahead)| {
            self.bracket(at?, is_ahead.into())
                .map(|found| (found.near, found.other))
        });
        let (near, other) = found.next()?;
        let other = other?;
        Some(self.code.place(if near.start == at {
            other.end
        } else {
            other.start
        }))
    }

    /// The other side of the part of the code before or after a place.
    pub fn beyond_part(&self, place: usize, is_ahead: bool) -> usize {
        let at = self.code.unit(place);
        let nodes = match &self.structure {
            // Then the original takes the code for empty.
            Structure::Plain => return 0,
            Structure::Tree(nodes) => nodes,
            Structure::Tokens(tokens) => {
                let tokens = joined(tokens);
                let mut parts = tokens.iter();
                let around = parts.clone().find(|part| part.start < at && at < part.end);
                let next = if is_ahead {
                    parts.find(|part| part.end > at && self.is_interesting(part))
                } else {
                    parts.rfind(|part| part.start < at && self.is_interesting(part))
                };
                let whole = 0..self.code.len();
                let part = around.or(next).unwrap_or(&whole);
                return self
                    .code
                    .place(if is_ahead { part.end } else { part.start });
            }
        };
        let mut part = nodes.innermost(at, Side::Around);
        let mut from = at;
        loop {
            let next = if is_ahead {
                nodes.child_after(part, from)
            } else {
                nodes.child_before(part, from)
            };
            let Some(next) = next else { break };
            let range = nodes.range(next);
            if self.is_worth_a_stop(nodes, next, is_ahead) {
                part = next;
            } else {
                from = if is_ahead { range.end } else { range.start };
            }
        }
        let range = nodes.range(part);
        let edge = if is_ahead { range.start } else { range.end };
        let pair = is_paired(nodes, part, is_ahead)
            .then(|| self.bracket(edge, is_ahead.into()))
            .flatten()
            .filter(|found| found.is_pair)
            .and_then(|found| found.other);
        let to = pair.unwrap_or(range);
        self.code.place(if is_ahead { to.end } else { to.start })
    }

    fn is_worth_a_stop(&self, nodes: &Nodes, part: Index, is_ahead: bool) -> bool {
        is_paired(nodes, part, is_ahead)
            || self.is_interesting(&nodes.range(part))
            || nodes.children(part).next().is_some()
    }

    /// Whether it is more than a sign between others.
    fn is_interesting(&self, part: &Range<usize>) -> bool {
        let is_more = |letter: char| !is_space(letter) && !",.;:".contains(letter);
        !part.is_empty() && (part.len() > 2 || self.code.text(part.clone()).contains(is_more))
    }

    /// The smallest part of the code around what is selected that is larger. All of the code is no part.
    pub fn around(&self, selected: Range<usize>) -> Option<Range<usize>> {
        let units = self.code.unit(selected.start)..self.code.unit(selected.end);
        let stack = |side| -> Vec<Range<usize>> {
            match &self.structure {
                Structure::Plain => vec![],
                Structure::Tree(nodes) => {
                    let stack = nodes.stack(units.start, side);
                    stack.into_iter().map(|part| nodes.range(part)).collect()
                }
                Structure::Tokens(tokens) => {
                    let has = |range: &Range<usize>| match side {
                        Side::Before => range.start < units.start && units.start <= range.end,
                        _ => range.start <= units.start && units.start < range.end,
                    };
                    let token = joined(tokens).into_iter().find(has);
                    token
                        .into_iter()
                        .chain(iter::once(0..self.code.len()))
                        .collect()
                }
            }
        };
        let mut parts = stack(Side::After);
        if units.is_empty() {
            let before = stack(Side::Before);
            if let (Some(own), Some(other)) = (parts.first(), before.first())
                && other.start >= own.start
                && other.end <= own.end
            {
                parts = before;
            }
        }
        parts.pop();
        let is_larger = |part: &Range<usize>| {
            part.start < units.start && part.end >= units.end
                || part.end > units.end && part.start <= units.start
        };
        let part = parts.into_iter().find(is_larger)?;
        Some(self.code.places(part))
    }
}

/// Tokens of the same kind that touch each other are one part.
fn joined(tokens: &Tokens) -> Vec<Range<usize>> {
    let joined =
        tokens.chunk_by(|(before, one), (after, other)| one == other && before.end == after.start);
    joined
        .map(|parts| parts[0].0.start..parts[parts.len() - 1].0.end)
        .collect()
}

fn is_paired(nodes: &Nodes, part: Index, is_ahead: bool) -> bool {
    let kind = nodes.kind(part);
    !if is_ahead {
        kind.closed_by
    } else {
        kind.opened_by
    }
    .is_empty()
}
