//! Links to web pages in a terminal: those that programs mark, and addresses in the text. Written
//! after the linkifier of xterm.js, its links of OSC 8 and its add-on for web links.

use std::ops::Range;

use url::Url;

use crate::engine::Engine;
use crate::screen::{Text, Width};

/// How far to look for the ends of a line that takes many rows, as JavaScript counts letters.
const FAR: usize = 2048;

/// An address or a path, and the cells that lead to it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Link {
    pub address: String,
    /// The first cell: its row, counted as by the [`Engine`], and its column.
    start: (usize, usize),
    /// After the last cell. The column is 0 if that is the last one of the row above.
    end: (usize, usize),
}

impl Link {
    pub(crate) const fn new(address: String, start: (usize, usize), end: (usize, usize)) -> Self {
        Self {
            address,
            start,
            end,
        }
    }

    /// The link on a cell. One that a program marked comes before one in the text.
    pub fn at(engine: &impl Engine, row: usize, column: usize) -> Option<Self> {
        let covering = |links: Vec<Self>| links.into_iter().find(|link| link.covers(row, column));
        covering(marked(engine, row)).or_else(|| covering(in_text(engine, row)))
    }

    pub(crate) fn covers(&self, row: usize, column: usize) -> bool {
        (self.start..self.end).contains(&(row, column))
    }

    /// Its cells in each row in view.
    pub fn in_view(&self, view: Range<usize>, columns: usize) -> Vec<Range<usize>> {
        let of_row = |row| {
            let from = if row == self.start.0 { self.start.1 } else { 0 };
            let to = if row == self.end.0 {
                self.end.1
            } else {
                columns
            };
            if (self.start.0..=self.end.0).contains(&row) {
                from..to
            } else {
                0..0
            }
        };
        view.map(of_row).collect()
    }
}

/// The links in a row that a program marked. Only addresses of web pages count, because anybody can
/// write to a terminal.
///
/// It goes through the cells exactly as the original, which mistakes the first cell of some links
/// that begin right after another one, and misses a link that has only the last cell of a row.
fn marked(engine: &impl Engine, row: usize) -> Vec<Link> {
    let is_page =
        |url: &str| Url::parse(url).is_ok_and(|url| matches!(url.scheme(), "http" | "https"));
    let content = engine.row(row).unwrap_or_default();
    let length = content.written();
    let mut links = vec![];
    let mut open: Option<(usize, String)> = None;
    for (column, cell) in content.cells.iter().enumerate().take(length) {
        if open.is_none() && cell.text == Text::Empty {
            continue;
        }
        let mut read = engine.link(row, column);
        let Some((start, address)) = &open else {
            open = read.map(|address| (column, address));
            continue;
        };
        let is_over = read.as_ref() != Some(address);
        if !is_over && column + 1 < length {
            continue;
        }
        let columns = *start..if is_over { column } else { column + 1 };
        let link = wrapped(engine, row, columns, address, &mut read);
        if is_page(address) {
            links.push(link);
        }
        open = read.map(|address| (column, address));
    }
    links
}

/// Goes on with a link in the rows that its line takes above and below. `read` becomes what was read
/// last, if anything was.
fn wrapped(
    engine: &impl Engine,
    row: usize,
    columns: Range<usize>,
    address: &str,
    read: &mut Option<String>,
) -> Link {
    let mut is_same = |row: usize, column: usize| {
        *read = engine.link(row, column);
        read.as_deref() == Some(address)
    };
    let written = |row: usize| engine.row(row).map_or(0, |row| row.written());
    let continues = |row: usize| engine.row(row).is_some_and(|row| row.continues);
    let (mut start, mut end) = ((row, columns.start), (row, columns.end));
    while start.1 == 0 && start.0 > 0 && continues(start.0) {
        let above = start.0 - 1;
        let last = written(above).checked_sub(1);
        let Some(mut column) = last.filter(|last| is_same(above, *last)) else {
            break;
        };
        while column > 0 && is_same(above, column - 1) {
            column -= 1;
        }
        start = (above, column);
    }
    while end.1 == written(end.0) && continues(end.0 + 1) {
        let below = end.0 + 1;
        let length = written(below);
        if length == 0 || !is_same(below, 0) {
            break;
        }
        let mut column = 1;
        while column < length && is_same(below, column) {
            column += 1;
        }
        end = (below, column);
    }
    Link {
        address: address.into(),
        start,
        end,
    }
}

/// The addresses in the line of a row, and in what it runs on from and into.
fn in_text(engine: &impl Engine, row: usize) -> Vec<Link> {
    let Some((first, line)) = whole_line(engine, row) else {
        return vec![];
    };
    let mut links = vec![];
    let mut from = 0;
    while let Some(found) = next_address(&line, from) {
        from = found.end;
        let address = String::from_utf16_lossy(&line[found.clone()]);
        if !is_page(&address) {
            continue;
        }
        let place = |(row, column), letters| after_letters(engine, row, column, letters);
        let start = place((first, 0), found.start);
        let end = start.and_then(|start| place(start, found.len()));
        if let Some((start, end)) = start.zip(end) {
            links.push(Link {
                address,
                start,
                end,
            });
        }
    }
    links
}

/// The first row of a line, and its text in the letters of JavaScript. It stops at spaces, which no
/// address has, and when it gets too long.
fn whole_line(engine: &impl Engine, row: usize) -> Option<(usize, Vec<u16>)> {
    const SPACE: u16 = b' ' as u16;
    let read = |row: usize| {
        let row = engine.row(row)?;
        let text: Vec<u16> = row.text(0..row.written()).encode_utf16().collect();
        Some((row.continues, text))
    };
    let (continues, mut line) = read(row)?;
    let mut first = row;
    let mut goes_on = continues && line.first() != Some(&SPACE);
    let mut length = 0;
    while goes_on {
        // The line began in a row that is gone. Then the original finds nothing.
        first = first.checked_sub(1)?;
        // It counts this row, but does not read it.
        if length >= FAR {
            break;
        }
        let (continues, above) = read(first)?;
        length += above.len();
        goes_on = continues && !above.contains(&SPACE);
        line.splice(0..0, above);
    }
    let (mut last, mut length) = (row, 0);
    while length < FAR {
        last += 1;
        let Some((_, below)) = read(last).filter(|(continues, _)| *continues) else {
            break;
        };
        length += below.len();
        line.extend_from_slice(&below);
        if below.contains(&SPACE) {
            break;
        }
    }
    Some((first, line))
}

/// The cell that so many letters lead to.
fn after_letters(
    engine: &impl Engine,
    mut row: usize,
    mut column: usize,
    letters: usize,
) -> Option<(usize, usize)> {
    let mut left = letters as isize;
    while left != 0 {
        let content = engine.row(row)?;
        // Cells that nothing was written to may be left out at the end.
        let columns = engine.size().columns() as usize;
        for at in column..columns {
            let cell = content.cells.get(at);
            if cell.is_none_or(|cell| cell.width != Width::Rest) {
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
            if left < 0 {
                return Some((row, at));
            }
        }
        row += 1;
        column = 0;
    }
    Some((row, column))
}

/// What the pattern of xterm.js finds:
/// ``(https?|HTTPS?):[/]{2}[^\s"'!*(){}|\\\^<>`]*[^\s"':,.!?{}|\\\^~\[\]`()<>]``
fn next_address(line: &[u16], from: usize) -> Option<Range<usize>> {
    const STARTS: [&str; 4] = ["https://", "http://", "HTTPS://", "HTTP://"];
    let is_in = |unit: u16, list: &str| {
        let one = char::from_u32(unit.into());
        one.is_some_and(|one| is_space(one) || list.contains(one))
    };
    (from..line.len()).find_map(|start| {
        let begins = |begin: &&str| {
            let letters = line[start..].iter().copied();
            begin.encode_utf16().eq(letters.take(begin.len()))
        };
        let body = start + STARTS.iter().find(|begin| begins(begin))?.len();
        let rest = line[body..].iter();
        let length = rest.take_while(|unit| !is_in(**unit, "\"'!*(){}|\\^<>`"));
        let last = body + length.count();
        let ends = |at: &usize| {
            let unit = line.get(*at);
            unit.is_some_and(|unit| !is_in(*unit, "\"':,.!?{}|\\^~[]`()<>"))
        };
        let end = (body..=last).rev().find(ends)?;
        Some(start..end + 1)
    })
}

/// As JavaScript knows them.
fn is_space(one: char) -> bool {
    one == '\u{feff}' || one.is_whitespace() && one != '\u{85}'
}

/// It has a host, and is written as a browser would write it up to there.
fn is_page(address: &str) -> bool {
    let Ok(url) = Url::parse(address) else {
        return false;
    };
    let person = match (url.username(), url.password()) {
        ("", _) => String::new(),
        (name, None | Some("")) => format!("{name}@"),
        (name, Some(password)) => format!("{name}:{password}@"),
    };
    let port = url.port().map_or(String::new(), |port| format!(":{port}"));
    // Chrome writes a star in a host in another way.
    let host = url.host_str().unwrap_or_default().replace('*', "%2A");
    let begin = format!("{}://{person}{host}{port}", url.scheme());
    address.to_lowercase().starts_with(&begin.to_lowercase())
}
