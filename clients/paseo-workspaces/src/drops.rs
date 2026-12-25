//! Where a tab goes that the user drags and drops.

use crate::panes::Side;

/// Where on what a pane shows a tab is let go.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DropPlace {
    /// It becomes a tab of this pane.
    Middle,
    /// It gets a new pane on this side.
    Beside(Side),
}

impl DropPlace {
    /// How far to the right and down it is, of a place with this width and height.
    pub fn at((x, y): (f32, f32), (width, height): (f32, f32)) -> Self {
        /// How much of the width and of the height the middle takes.
        const MIDDLE: f32 = 0.4;
        /// Closer than this to the left or the right end, that side wins in the corners.
        const EDGE: f32 = 0.15;
        let is_middle = |at: f32, size: f32| {
            let before = size * ((1. - MIDDLE) / 2.);
            (before..=size - before).contains(&at)
        };
        if is_middle(x, width) && is_middle(y, height) {
            return Self::Middle;
        }
        let ends = [
            (Side::Left, x, width),
            (Side::Right, width - x, width),
            (Side::Above, y, height),
            (Side::Below, height - y, height),
        ];
        let at_edge = ends.iter().find(|(_, far, size)| *far <= size * EDGE);
        let nearest = || ends.iter().min_by(|one, other| one.1.total_cmp(&other.1));
        let side = at_edge.or_else(nearest).map(|(side, ..)| *side);
        side.map_or(Self::Middle, Self::Beside)
    }
}

/// Where a dragged tab goes in a row of tabs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Insertion {
    /// The mark is before the tab that is there now.
    pub mark: usize,
    /// The place that the tab has afterwards.
    pub index: usize,
}

impl Insertion {
    /// A tab is dragged over the tab `over` of a row, and `is_after` its middle. `from` is where it
    /// was, if that is the same row.
    pub fn new(over: usize, is_after: bool, from: Option<usize>) -> Self {
        let mark = over + usize::from(is_after);
        let leaves_before = from.is_some_and(|from| from < mark);
        Self {
            mark,
            index: mark - usize::from(leaves_before),
        }
    }
}
