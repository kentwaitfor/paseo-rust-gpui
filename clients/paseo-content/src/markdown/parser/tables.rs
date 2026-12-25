//! Tables: their second line, and their cells.

use super::inlines::Inlines;
use super::text::*;
use super::tree::{Align, Builder, Kind};

/// The number of columns, if the line at `beg` is the one under a table's head, and where it ends.
pub fn columns(text: &[u8], beg: usize) -> Option<(usize, usize)> {
    let is = |off: usize, c: u8| text.get(off) == Some(&c);
    let skip = |mut off: usize| {
        while off < text.len() && is_whitespace(text[off]) {
            off += 1;
        }
        off
    };
    let mut off = beg;
    let mut has_pipe = is(off, b'|');
    if has_pipe {
        off = skip(off + 1);
    }
    let mut columns = 0;
    loop {
        off += usize::from(is(off, b':'));
        if !is(off, b'-') {
            return None;
        }
        while is(off, b'-') {
            off += 1;
        }
        off = skip(off + usize::from(is(off, b':')));
        columns += 1;
        let is_delimited = is(off, b'|');
        if is_delimited {
            has_pipe = true;
            off = skip(off + 1);
        }
        if off >= text.len() || is_newline(text[off]) {
            return has_pipe.then_some((columns, off));
        }
        if !is_delimited {
            return None;
        }
    }
}

fn alignments(text: &[u8], line: Line, columns: usize) -> Vec<Align> {
    let mut off = line.beg;
    let mut next = || {
        while off < line.end && text[off] != b'-' {
            off += 1;
        }
        let left = off > line.beg && text[off - 1] == b':';
        while off < line.end && text[off] == b'-' {
            off += 1;
        }
        let right = off < line.end && text[off] == b':';
        match (left, right) {
            (true, true) => Align::Center,
            (true, false) => Align::Left,
            (false, true) => Align::Right,
            (false, false) => Align::Unset,
        }
    };
    (0..columns).map(|_| next()).collect()
}

/// Whether a table has so many columns and so little text that md4c shows it as a paragraph.
pub fn is_too_sparse(lines: &[Line], columns: usize) -> bool {
    let rows = lines.len();
    let size = rows + lines.iter().map(|line| line.end - line.beg).sum::<usize>();
    columns > 32 && rows > 4096 / columns && size / columns < rows / 4
}

pub fn write(
    text: &[u8],
    lines: &[Line],
    columns: usize,
    spans: &mut Inlines,
    builder: &mut Builder,
) {
    let aligns = alignments(text, lines[1], columns);
    builder.enter(Kind::TableHead);
    write_row(text, lines[0], true, &aligns, spans, builder);
    builder.leave();
    if lines.len() > 2 {
        builder.enter(Kind::TableBody);
        for line in &lines[2..] {
            write_row(text, *line, false, &aligns, spans, builder);
        }
        builder.leave();
    }
}

fn write_row(
    text: &[u8],
    line: Line,
    header: bool,
    aligns: &[Align],
    spans: &mut Inlines,
    builder: &mut Builder,
) {
    let mut bounds = vec![line.beg];
    bounds.extend(spans.cell_bounds(line));
    bounds.push(line.end + 1);
    let mut cells = bounds
        .windows(2)
        .map(|bounds| (bounds[0], bounds[1] - 1))
        .filter(|(beg, end)| beg < end);
    builder.enter(Kind::Row);
    for align in aligns {
        builder.enter(Kind::Cell {
            header,
            align: *align,
        });
        if let Some((mut beg, mut end)) = cells.next() {
            while beg < end && is_whitespace(text[beg]) {
                beg += 1;
            }
            while end > beg && is_whitespace(text[end - 1]) {
                end -= 1;
            }
            spans.write(
                &[Line {
                    beg,
                    end,
                    indent: 0,
                }],
                builder,
            );
        }
        builder.leave();
    }
    builder.leave();
}
