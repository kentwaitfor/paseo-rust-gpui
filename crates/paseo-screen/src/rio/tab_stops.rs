//! Where tabs go. xterm.js keeps the stops for each screen, and rio-vt has one list for both.

const DISTANCE: usize = 8;

#[derive(Debug, Clone)]
pub struct TabStops {
    /// It never gets shorter, because stops outlive a terminal that was narrower for a while.
    stops: Vec<bool>,
    columns: usize,
}

impl TabStops {
    pub fn new(columns: usize) -> Self {
        let mut tabs = Self {
            stops: vec![],
            columns,
        };
        tabs.add_from(0);
        tabs
    }

    pub fn resize(&mut self, columns: usize) {
        self.columns = columns;
        let start = if self.is_stop(columns) {
            columns
        } else {
            self.before(columns)
        };
        self.add_from(start);
    }

    /// The column can be one past the last.
    pub fn set(&mut self, column: usize, stop: bool) {
        if self.stops.len() <= column {
            self.stops.resize(column + 1, false);
        }
        self.stops[column] = stop;
    }

    pub fn clear(&mut self) {
        self.stops.fill(false);
    }

    pub fn after(&self, column: usize) -> usize {
        let last = self.columns - 1;
        (column + 1..last)
            .find(|column| self.is_stop(*column))
            .unwrap_or(last)
    }

    pub fn before(&self, column: usize) -> usize {
        let found = (0..column).rev().find(|column| self.is_stop(*column));
        found.unwrap_or(0).min(self.columns - 1)
    }

    fn is_stop(&self, column: usize) -> bool {
        self.stops.get(column).copied().unwrap_or(false)
    }

    fn add_from(&mut self, start: usize) {
        for column in (start..self.columns).step_by(DISTANCE) {
            self.set(column, true);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn new_stops_follow_the_last_one() {
        let mut tabs = TabStops::new(20);
        assert_eq!((tabs.after(0), tabs.after(8), tabs.after(16)), (8, 16, 19));
        tabs.set(18, true);
        tabs.resize(40);
        assert_eq!((tabs.after(16), tabs.after(18)), (18, 26));
        tabs.clear();
        assert_eq!((tabs.after(3), tabs.before(3)), (39, 0));
    }
}
