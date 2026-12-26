//! Room that is kept free below lines, for what somebody writes about them.

use std::collections::HashMap;

use super::{Side, Spot};

/// How high the room below each line is.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Rooms(HashMap<String, HashMap<(Side, u64), f64>>);

impl FromIterator<(Spot, f64)> for Rooms {
    fn from_iter<T: IntoIterator<Item = (Spot, f64)>>(rooms: T) -> Self {
        let mut files: HashMap<_, HashMap<_, _>> = HashMap::new();
        for (spot, height) in rooms {
            let lines = files.entry(spot.path).or_default();
            lines.insert((spot.side, spot.number), height);
        }
        Self(files)
    }
}

impl Rooms {
    pub(super) fn below(&self, path: &str, side: Side, number: u64) -> Option<f64> {
        self.0.get(path)?.get(&(side, number)).copied()
    }
}
