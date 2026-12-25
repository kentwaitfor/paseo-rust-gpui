//! A click with Alt moves the cursor to that place, with arrow keys. Written after `MoveToCell` of
//! xterm.js.

use std::ops::Range;

use crate::engine::Engine;

const UP: char = 'A';
const DOWN: char = 'B';
const RIGHT: char = 'C';
const LEFT: char = 'D';

/// The keys that bring the cursor to a cell of the screen.
pub fn keys_to(engine: &impl Engine, row: usize, column: usize) -> String {
    let columns = engine.size().columns() as usize;
    let cursor = engine.cursor();
    let start = if engine.modes().application_cursor {
        "\x1bO"
    } else {
        "\x1b["
    };
    let press = |key: char, times: usize| format!("{start}{key}").repeat(times);
    if engine.modes().full_screen {
        return on_full_screen(engine, row, column, &press);
    }
    // A shell only knows its line, in which the rows follow each other.
    let from = cursor.row * columns + cursor.column;
    let to = row * columns + column;
    press(if from > to { LEFT } else { RIGHT }, from.abs_diff(to))
}

fn on_full_screen(
    engine: &impl Engine,
    row: usize,
    column: usize,
    press: &dyn Fn(char, usize) -> String,
) -> String {
    let cursor = engine.cursor();
    let continues = |row| engine.row(row).is_some_and(|row| row.continues);
    let first = |mut row: usize| {
        while row > 0 && continues(row) {
            row -= 1;
        }
        row
    };
    let (from, to) = (first(cursor.row), first(row));
    let up = cursor.row > row;
    // The keys skip the rows that continue a line.
    let passed = 0..from.abs_diff(to);
    let skipped = passed
        .clone()
        .filter(|passed| {
            let row = if up {
                from.checked_sub(*passed)
            } else {
                Some(from + passed)
            };
            row.is_some_and(continues)
        })
        .count();
    let rows = passed.len() - skipped;
    let mut keys = String::new();
    let mut start = cursor.row;
    if rows > 0 {
        let back = leftward(engine, (cursor.row, cursor.column), from);
        keys += &press(LEFT, back);
        keys += &press(if up { UP } else { DOWN }, rows);
        start = to;
    }
    let (start, end) = ((start, cursor.column), (row, column));
    keys + &if start < end {
        press(RIGHT, rightward(engine, start, end))
    } else {
        press(LEFT, leftward(engine, start, row))
    }
}

/// How many characters there are between two cells, each a row and a column. A wide one counts
/// once.
fn rightward(engine: &impl Engine, start: (usize, usize), end: (usize, usize)) -> usize {
    let columns = engine.size().columns() as usize;
    (start.0..=end.0)
        .map(|row| {
            let first = if row == start.0 { start.1 } else { 0 };
            let last = if row == end.0 { end.1 } else { columns };
            characters(engine, row, first..last)
        })
        .sum()
}

/// The original does not count the row in which it ends, so a click to the left in the same row
/// moves nothing.
fn leftward(engine: &impl Engine, start: (usize, usize), end_row: usize) -> usize {
    let columns = engine.size().columns() as usize;
    (end_row + 1..=start.0)
        .map(|row| {
            let last = if row == start.0 { start.1 + 1 } else { columns };
            characters(engine, row, 0..last)
        })
        .sum()
}

fn characters(engine: &impl Engine, row: usize, columns: Range<usize>) -> usize {
    let text = engine.row(row).unwrap_or_default().text(columns);
    text.encode_utf16().count()
}
