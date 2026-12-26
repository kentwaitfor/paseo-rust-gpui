//! Paths of files and folders in the text of a terminal. Whoever knows the files has to say which of
//! them lead somewhere.

mod written;

use crate::engine::Engine;
use crate::links::Link;
use crate::screen::Width;

/// As JavaScript counts letters.
const LONGEST_LINE: usize = 2000;
/// Also how far to look for the ends of a line that takes many rows.
const LONGEST_PATH: usize = 500;
/// Of those that lead somewhere, only so many of a line are links.
pub const MOST: usize = 10;

/// The paths in the line of a row, and in what it runs on from and into. The address of each is its
/// text, such as `src/main.rs:12`. Later ones can cover the same cells as earlier ones.
pub fn paths(engine: &impl Engine, row: usize) -> Vec<Link> {
    let Some((first, line)) = whole_line(engine, row) else {
        return vec![];
    };
    if line.is_empty() || letters(&line) > LONGEST_LINE {
        return vec![];
    }
    let found = written::find(&line).into_iter();
    let found = found.filter(|path| letters(path.path) <= LONGEST_PATH);
    let links = found.filter_map(|path| {
        let address = path.text()?;
        let place = |byte: usize| after_letters(engine, first, letters(&line[..byte]));
        let all = path.all();
        Some(Link::new(address, place(all.start)?, place(all.end)?))
    });
    links.collect()
}

/// The links among these, of which `leads` tells whether they lead somewhere.
pub fn links(paths: &[Link], leads: impl Fn(&str) -> bool) -> Vec<Link> {
    let links = paths.iter().filter(|link| leads(&link.address));
    links.take(MOST).cloned().collect()
}

fn letters(text: &str) -> usize {
    text.encode_utf16().count()
}

/// The first row of a line, and its text without the spaces at the end of each row.
fn whole_line(engine: &impl Engine, row: usize) -> Option<(usize, String)> {
    let read = |row: usize| {
        let row = engine.row(row)?;
        Some(row.text(0..row.written()))
    };
    let continues = |row: usize| engine.row(row).is_some_and(|row| row.continues);
    let (mut first, mut line, mut length) = (row, read(row)?, 0);
    while first > 0 && continues(first) && length < LONGEST_PATH {
        first -= 1;
        let above = read(first)?;
        length += letters(&above);
        line.insert_str(0, &above);
    }
    let (mut last, mut length) = (row, 0);
    while continues(last + 1) && length < LONGEST_PATH {
        last += 1;
        let below = read(last)?;
        length += letters(&below);
        line.push_str(&below);
    }
    Some((first, line))
}

/// The cell that so many letters lead to, or the end of a row. It counts as the original, which
/// forgets the spaces that [`whole_line`] left out.
fn after_letters(engine: &impl Engine, mut row: usize, letters: usize) -> Option<(usize, usize)> {
    if letters == 0 {
        return Some((row, 0));
    }
    let mut left = letters as isize;
    let columns = engine.size().columns() as usize;
    loop {
        let content = engine.row(row)?;
        for at in 0..columns {
            let cell = content.cells.get(at);
            let width = cell.map_or(Width::Narrow, |cell| cell.width);
            if width != Width::Rest {
                let units = cell.map_or(0, |cell| cell.text.units());
                left -= units.max(1) as isize;
                // The next character is wide and did not fit here.
                let next = (at + 1 == columns && units == 0).then(|| engine.row(row + 1));
                let is_gap = next.flatten().is_some_and(|next| {
                    let first = next.cells.first();
                    next.continues && first.is_some_and(|cell| cell.width == Width::Wide)
                });
                left += isize::from(is_gap);
            }
            if left <= 0 {
                return Some((row, at + width.cells()));
            }
        }
        row += 1;
    }
}
