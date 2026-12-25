use std::ops::Range;
use std::ptr;

use super::{LINE_FEED, Structure, Syntax};
use crate::lezer::spec::Node;
use crate::lezer::{Index, Nodes, Side};
use crate::stream;

/// Each opening one is before the one that closes it.
const BRACKETS: &str = "()[]{}";
/// It looks for the other bracket about so far, if the language does not know which one it is.
const FARTHEST: usize = 10_000;

/// What the caret is beside, such as a bracket or the start of a tag.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Brackets {
    pub near: Range<usize>,
    /// What it goes with, or what is there instead.
    pub other: Option<Range<usize>>,
    /// Whether both belong together.
    pub is_pair: bool,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Direction {
    Back,
    Ahead,
}

use Direction::{Ahead, Back};

impl From<bool> for Direction {
    fn from(is_ahead: bool) -> Self {
        if is_ahead { Ahead } else { Back }
    }
}

impl Direction {
    const fn side(self) -> Side {
        match self {
            Back => Side::Before,
            Ahead => Side::After,
        }
    }

    const fn other(self) -> Self {
        match self {
            Back => Ahead,
            Ahead => Back,
        }
    }
}

/// Which bracket it is, and whether it closes.
fn bracket(unit: u16) -> Option<(usize, bool)> {
    let place = BRACKETS
        .bytes()
        .position(|known| u16::from(known) == unit)?;
    Some((place / 2, place % 2 == 1))
}

/// The kinds that go with this one in a direction. There are none if it doesn't start anything there.
fn partners(kind: &Node, direction: Direction) -> Option<Vec<&str>> {
    let named = match direction {
        Back => kind.opened_by,
        Ahead => kind.closed_by,
    };
    if !named.is_empty() {
        return Some(named.to_vec());
    }
    let place = BRACKETS.find(kind.name).filter(|_| kind.name.len() == 1)?;
    match (direction, place % 2) {
        (Ahead, 0) => Some(vec![&BRACKETS[place + 1..place + 2]]),
        (Back, 1) => Some(vec![&BRACKETS[place - 1..place]]),
        _ => None,
    }
}

/// What a letter is part of. A bracket in a text doesn't go with one that is code.
#[derive(Clone, Copy)]
pub(super) enum Kind {
    Plain,
    Part(&'static Node),
    Token(Option<stream::Kind>),
}

impl PartialEq for Kind {
    fn eq(&self, other: &Self) -> bool {
        match (self, other) {
            (Kind::Plain, Kind::Plain) => true,
            (Kind::Part(one), Kind::Part(other)) => ptr::eq(*one, *other),
            (Kind::Token(one), Kind::Token(other)) => one == other,
            _ => false,
        }
    }
}

impl Syntax {
    /// What is marked while the caret is at a place.
    pub fn brackets(&self, caret: usize) -> Option<Brackets> {
        let at = self.code.unit(caret);
        let before = at.checked_sub(1);
        let after = (at < self.code.len()).then_some(at + 1);
        let found = self
            .bracket(at, Back)
            .or_else(|| self.bracket(before?, Ahead))
            .or_else(|| self.bracket(at, Ahead))
            .or_else(|| self.bracket(after?, Back))?;
        Some(Brackets {
            near: self.code.places(found.near),
            other: found.other.map(|range| self.code.places(range)),
            is_pair: found.is_pair,
        })
    }

    /// What the bracket before or after a place goes with, or what is there instead.
    pub fn beyond_bracket(&self, place: usize, is_ahead: bool) -> Option<Range<usize>> {
        let other = self
            .bracket(self.code.unit(place), is_ahead.into())?
            .other?;
        Some(self.code.places(other))
    }

    pub(super) fn bracket(&self, at: usize, direction: Direction) -> Option<Brackets> {
        if let Structure::Tree(nodes) = &self.structure {
            let inner = nodes.innermost(at, direction.side());
            for part in std::iter::once(inner).chain(nodes.parents(inner)) {
                let range = nodes.range(part);
                let is_at = match direction {
                    Ahead => range.start <= at && at < range.end,
                    Back => range.start < at && at <= range.end,
                };
                if let Some(partners) = partners(nodes.kind(part), direction).filter(|_| is_at) {
                    return Some(in_tree(nodes, part, direction, &partners));
                }
            }
        }
        self.in_text(at, direction)
    }

    pub(super) fn kind(&self, at: usize, side: Side) -> Kind {
        match &self.structure {
            Structure::Plain => Kind::Plain,
            Structure::Tree(nodes) => Kind::Part(nodes.kind(nodes.innermost(at, side))),
            Structure::Tokens(tokens) => {
                let token = tokens.partition_point(|(range, _)| match side {
                    Side::Before => range.end < at,
                    Side::Around | Side::After => range.end <= at,
                });
                let token = tokens.get(token).filter(|(range, _)| match side {
                    Side::Before | Side::Around => range.start < at,
                    Side::After => range.start <= at,
                });
                Kind::Token(token.map(|(_, kind)| *kind))
            }
        }
    }

    fn in_text(&self, at: usize, direction: Direction) -> Option<Brackets> {
        let units = &self.code.0;
        let near = match direction {
            Back => at.checked_sub(1)?,
            Ahead => at,
        };
        let (own, closes) = bracket(*units.get(near)?)?;
        if closes != (direction == Back) {
            return None;
        }
        let kind = self.kind(at, direction.side());
        let found = |other: Option<usize>, is_pair| Brackets {
            near: near..near + 1,
            other: other.map(|other| other..other + 1),
            is_pair,
        };
        let (mut depth, mut distance, mut at) = (0, 0, at);
        // The original goes from line to line, and only then looks how far it is.
        while distance <= FARTHEST {
            let line = match direction {
                Ahead if at == units.len() => return Some(found(None, false)),
                Ahead if units[at] == LINE_FEED => at..at + 1,
                Ahead => at..self.code.line_end(at),
                Back if at == 0 => return Some(found(None, false)),
                Back if units[at - 1] == LINE_FEED => at - 1..at,
                Back => self.code.line_start(at)..at,
            };
            for step in 0..line.len() {
                let place = match direction {
                    Ahead => line.start + step,
                    Back => line.end - 1 - step,
                };
                let Some((other, closes)) = bracket(units[place]) else {
                    continue;
                };
                if self.kind(place, Side::After) != kind {
                    continue;
                }
                if closes == (direction == Back) {
                    depth += 1;
                } else if depth == 1 {
                    return Some(found(Some(place), other == own));
                } else {
                    depth -= 1;
                }
            }
            distance += line.len();
            at = match direction {
                Ahead => line.end,
                Back => line.start,
            };
        }
        let is_at_end = match direction {
            Ahead => at == units.len(),
            Back => at == 0,
        };
        is_at_end.then(|| found(None, false))
    }
}

/// Looks for the other one among the parts beside it.
fn in_tree(nodes: &Nodes, part: Index, direction: Direction, partners: &[&str]) -> Brackets {
    let near = nodes.range(part);
    let siblings = nodes.parent(part).map(|parent| nodes.children(parent));
    let siblings = siblings.into_iter().flatten().filter(|sibling| {
        let range = nodes.range(*sibling);
        match direction {
            Ahead => range.start >= near.end && range.end > near.end,
            Back => range.end <= near.start && range.start < near.start,
        }
    });
    let mut siblings: Vec<_> = siblings.collect();
    if direction == Back {
        siblings.reverse();
    }
    let mut depth = 0;
    for sibling in siblings {
        let (kind, range) = (nodes.kind(sibling), nodes.range(sibling));
        if depth == 0 && partners.contains(&kind.name) && !range.is_empty() {
            return Brackets {
                near,
                other: Some(range),
                is_pair: true,
            };
        }
        if self::partners(kind, direction).is_some() {
            depth += 1;
        } else if self::partners(kind, direction.other()).is_some() {
            if depth == 0 {
                return Brackets {
                    near,
                    other: Some(range).filter(|range| !range.is_empty()),
                    is_pair: false,
                };
            }
            depth -= 1;
        }
    }
    Brackets {
        near,
        other: None,
        is_pair: false,
    }
}
