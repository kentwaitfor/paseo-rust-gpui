//! Which rows a reader has to draw again.

use std::hash::{DefaultHasher, Hash, Hasher};

use crate::engine::Lines;

/// Remembers what one reader saw last. Several readers can look at different places of the same
/// terminal, each with its own.
#[derive(Debug, Clone, Default)]
pub struct Changes {
    seen: Vec<u64>,
}

impl Changes {
    /// The rows that show something else than the last time, from 0 at the top. `first` is the line
    /// that the reader has at its top, and it shows as many rows as the terminal has.
    pub fn since_last(&mut self, lines: &impl Lines, first: usize) -> Vec<usize> {
        let end = lines.count().min(first + lines.rows());
        let shown: Vec<u64> = (first..end).map(|line| print(lines, line)).collect();
        let changed = (0..shown.len())
            .filter(|&row| self.seen.get(row) != Some(&shown[row]))
            .collect();
        self.seen = shown;
        changed
    }
}

fn print(lines: &impl Lines, line: usize) -> u64 {
    let mut hasher = DefaultHasher::new();
    let mut text = String::new();
    lines.columns().hash(&mut hasher);
    lines.continues(line).hash(&mut hasher);
    for column in 0..lines.columns() {
        let cell = lines.cell(line, column);
        cell.hash(&mut hasher);
        if cell.linked {
            lines.link(line, column).hash(&mut hasher);
        }
        lines.push_text(line, column, &mut text);
        text.push('\n');
    }
    text.hash(&mut hasher);
    hasher.finish()
}
