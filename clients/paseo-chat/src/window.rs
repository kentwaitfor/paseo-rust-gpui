//! Which of the settled rows are in the list.
//!
//! A chat opens with its newest rows. The older ones come in when somebody scrolls up to them.

use crate::layout::Placed;

/// At least so many rows come in at a time.
const ROWS: usize = 20;

/// Where the list starts.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Window(Start);

#[derive(Debug, Clone, Default, PartialEq, Eq)]
enum Start {
    /// There was no row yet.
    #[default]
    Unknown,
    /// Every row is in the list.
    Everything,
    /// Those above the row with this ID are not.
    Row(String),
}

impl Window {
    /// The first row that is in the list. If the row where it started is gone, the list starts
    /// anew with the newest rows.
    pub fn start(&mut self, settled: &[Placed]) -> usize {
        match &self.0 {
            Start::Everything => return 0,
            Start::Row(id) => {
                if let Some(start) = position(settled, id) {
                    return start;
                }
            }
            Start::Unknown if settled.is_empty() => return 0,
            Start::Unknown => {}
        }
        let start = start_of(settled, ROWS);
        self.0 = match start {
            0 => Start::Everything,
            start => Start::at(settled, start),
        };
        start
    }

    /// Takes in some more rows. `false` if there are none.
    pub fn widen(&mut self, settled: &[Placed]) -> bool {
        let start = self.start(settled);
        if start == 0 {
            return false;
        }
        self.0 = Start::at(settled, start_of(&settled[..start], ROWS));
        true
    }

    /// Takes in this row and those below it. `false` if there is nothing to do.
    pub fn reveal(&mut self, settled: &[Placed], id: &str) -> bool {
        let start = self.start(settled);
        let Some(row) = position(&settled[..start], id) else {
            return false;
        };
        self.0 = Start::at(settled, start_of(&settled[..=row], 1));
        true
    }
}

impl Start {
    fn at(settled: &[Placed], start: usize) -> Self {
        Self::Row(settled[start].item.id().to_owned())
    }
}

fn position(settled: &[Placed], id: &str) -> Option<usize> {
    settled.iter().position(|placed| placed.item.id() == id)
}

/// Where the last rows start, if there should be so many of them and no turn is cut.
fn start_of(settled: &[Placed], rows: usize) -> usize {
    let mut start = settled.len().saturating_sub(rows);
    while start > 0 && settled[start - 1].item.goes_on_with(&settled[start].item) {
        start -= 1;
    }
    start
}
