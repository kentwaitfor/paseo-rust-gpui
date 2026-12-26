//! Going through the list of workspaces with keys: to the one with a number, or to the one beside.
//!
//! As in the original, this also reaches those that are hidden behind "Show more".

use crate::key::WorkspaceKey;
use crate::list::{Body, List, Rows};
use crate::switcher::Direction;

/// So many have a number.
const NUMBERED: usize = 9;

impl List {
    /// From top to bottom.
    pub fn reached(&self) -> impl Iterator<Item = &WorkspaceKey> {
        let pinned = self.pinned.iter().map(|pinned| &pinned.rows);
        let groups = match &self.workspaces.body {
            Body::Groups(groups) => &**groups,
            Body::Folded(_) | Body::Empty(_) => &[],
        };
        let all = pinned.chain(groups.iter().map(|group| &group.rows));
        all.flat_map(|rows: &Rows| &rows.reached)
            .map(|own| &own.key)
    }

    /// The first one has the number 1.
    pub fn numbered(&self, number: usize) -> Option<&WorkspaceKey> {
        let place = number.checked_sub(1).filter(|place| *place < NUMBERED)?;
        self.reached().nth(place)
    }

    pub fn number(&self, key: &WorkspaceKey) -> Option<usize> {
        let place = self.reached().take(NUMBERED).position(|own| own == key)?;
        Some(place + 1)
    }

    /// Behind the last one comes the first. Without a current one in the list, it begins at the end
    /// that it comes from.
    pub fn beside(
        &self,
        current: Option<&WorkspaceKey>,
        direction: Direction,
    ) -> Option<&WorkspaceKey> {
        let count = self.reached().count();
        let current = current.and_then(|key| self.reached().position(|own| own == key));
        let place = match (direction, current) {
            (Direction::Next, None) => 0,
            (Direction::Previous, None) => count.checked_sub(1)?,
            (Direction::Next, Some(at)) => (at + 1) % count,
            (Direction::Previous, Some(at)) => (at + count - 1) % count,
        };
        self.reached().nth(place)
    }
}
