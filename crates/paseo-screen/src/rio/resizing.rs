//! Resizing as xterm.js does it in `Buffer.resize` and `BufferReflow.ts`, on rio-vt's cells.

use rio_vt::crosswords::grid::row::Row;
use rio_vt::crosswords::grid::{Dimensions, Grid};
use rio_vt::crosswords::pos::{Column, Line, Pos};
use rio_vt::crosswords::square::{Square, Wide};

use super::place_of_cursor;

#[derive(Debug, Clone)]
struct Item {
    cells: Vec<Square>,
    /// Its text ran on from the line above.
    continues: bool,
}

/// The lines of one screen from the oldest to the newest, and the cursor as xterm.js keeps it.
#[derive(Debug)]
pub struct Buffer {
    lines: Vec<Item>,
    columns: usize,
    rows: usize,
    /// The line at the top of the screen.
    base: usize,
    column: usize,
    row: usize,
    saved_column: usize,
    saved_line: usize,
    /// How many of the oldest lines had no place.
    lost_lines: usize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Main {
        history: usize,
        /// The place of the oldest line in the ring of xterm.js.
        ring_start: usize,
    },
    /// Its lines are cut off, not wrapped again.
    Alternate,
}

fn has_content(cell: &Square) -> bool {
    matches!(cell.wide(), Wide::Wide | Wide::Spacer) || !cell.is_bg_only() && cell.c() != '\0'
}

impl Item {
    fn blank(columns: usize, continues: bool) -> Self {
        Self {
            cells: vec![Square::default(); columns],
            continues,
        }
    }

    /// The columns up to the last text.
    fn length(&self) -> usize {
        let last = self.cells.iter().rposition(has_content);
        last.map_or(0, |last| last + 1)
    }

    fn resize(&mut self, columns: usize) {
        self.cells.resize(columns, Square::default());
        if self.is_wide(columns - 1) {
            self.cells[columns - 1] = Square::default();
        }
    }

    fn is_wide(&self, column: usize) -> bool {
        self.cells.get(column).is_some_and(|cell| cell.is_wide())
    }
}

impl Buffer {
    /// Takes all lines out of the grid, which is empty afterwards.
    pub fn take(grid: &mut Grid<Square>, first_continues: bool, saved_line: usize) -> Self {
        let (columns, rows, base) = (grid.columns(), grid.screen_lines(), grid.history_size());
        let (column, row) = place_of_cursor(grid);
        let saved = &grid.saved_cursor;
        let saved_column = saved.pos.col.0 + usize::from(saved.should_wrap);

        let taken = grid.raw.take_all();
        grid.raw
            .replace_inner((0..rows).map(|_| Row::new(columns)).collect());
        let mut continues = first_continues;
        // rio-vt has the newest line first.
        let lines = taken.into_iter().rev().map(|row| {
            let mut cells = row.inner;
            let last = &mut cells[columns - 1];
            let runs_on = last.wrapline();
            last.set_wrapline(false);
            if last.wide() == Wide::LeadingSpacer {
                *last = Square::default();
            }
            Item {
                cells,
                continues: std::mem::replace(&mut continues, runs_on),
            }
        });
        Self {
            lines: lines.collect(),
            columns,
            rows,
            base,
            column,
            row,
            saved_column,
            saved_line,
            lost_lines: 0,
        }
    }

    pub fn saved_line(&self) -> usize {
        self.saved_line
    }

    pub fn lost_lines(&self) -> usize {
        self.lost_lines
    }

    /// Fills a grid that has the new size. Returns whether the oldest line continues another.
    pub fn put_back(mut self, grid: &mut Grid<Square>) -> bool {
        let (columns, rows) = (self.columns, self.rows);
        self.lines
            .resize(self.base + rows, Item::blank(columns, false));
        for line in 1..self.lines.len() {
            if self.lines[line].continues {
                self.lines[line - 1].cells[columns - 1].set_wrapline(true);
            }
        }
        let first_continues = self.lines[0].continues;
        let lines = self.lines.into_iter().rev();
        grid.raw.replace_inner(
            lines
                .map(|line| Row::from_vec(line.cells, columns))
                .collect(),
        );

        let place =
            |row: usize, column: usize| Pos::new(Line(row as i32), Column(column.min(columns - 1)));
        grid.cursor.pos = place(self.row, self.column);
        grid.cursor.should_wrap = self.column >= columns;
        let saved_row = self.saved_line.saturating_sub(self.base).min(rows - 1);
        grid.saved_cursor.pos = place(saved_row, self.saved_column);
        grid.saved_cursor.should_wrap = false;
        first_continues
    }

    pub fn resize(mut self, columns: usize, rows: usize, kind: Kind) -> Self {
        let most = match kind {
            Kind::Main { history, .. } => rows + history,
            Kind::Alternate => rows,
        };
        if columns > self.columns {
            for line in &mut self.lines {
                line.resize(columns);
            }
        }

        // Lines come back from the history only if there is nothing below the cursor.
        let mut came_back = 0;
        for _ in self.rows..rows {
            if self.lines.len() >= rows + self.base {
                continue;
            }
            if self.base > 0 && self.lines.len() <= self.base + self.row + came_back + 1 {
                self.base -= 1;
                came_back += 1;
            } else {
                self.lines.push(Item::blank(columns, false));
            }
        }
        for _ in rows..self.rows {
            if self.lines.len() <= rows + self.base {
                continue;
            }
            if self.lines.len() > self.base + self.row + 1 {
                self.lines.pop();
            } else {
                self.base += 1;
            }
        }
        let gone = self.lines.len().saturating_sub(most);
        self.lines.drain(..gone);
        self.lost_lines += gone;
        self.base = self.base.saturating_sub(gone);
        self.saved_line = self.saved_line.saturating_sub(gone);

        self.column = self.column.min(columns - 1);
        self.row = self.row.min(rows - 1) + came_back;
        self.saved_column = self.saved_column.min(columns - 1);

        if let Kind::Main { ring_start, .. } = kind {
            if columns > self.columns {
                self.widen(columns, rows);
            } else if columns < self.columns {
                self.narrow(columns, rows, most, ring_start);
            }
        }
        for line in &mut self.lines {
            line.resize(columns);
        }
        self.columns = columns;
        self.rows = rows;
        let last_row = self.lines.len().saturating_sub(self.base + 1);
        self.row = self.row.min(last_row);
        self
    }

    /// The line with the cursor.
    fn line(&self) -> usize {
        self.base + self.row
    }

    fn widen(&mut self, columns: usize, rows: usize) {
        let cursor = self.line();
        let lines = std::mem::take(&mut self.lines);
        let count = lines.len();
        self.lines.reserve(count);
        let mut start = 0;
        while start < count {
            let after = &lines[start + 1..];
            let more = after.iter().take_while(|line| line.continues).count();
            let end = start + 1 + more;
            let group = &lines[start..end];
            // xterm.js leaves the text at the cursor to the program.
            if group.len() == 1 || (start..end).contains(&cursor) {
                self.lines.extend_from_slice(group);
            } else {
                let made = cut(&join(group, self.columns), columns);
                let mut made: Vec<Item> = made.into_iter().map(|(line, _)| line).collect();
                if made.is_empty() {
                    made.push(Item::blank(columns, false));
                }
                made[0].continues = group[0].continues;
                self.lines.append(&mut made);
            }
            start = end;
        }

        let removed = count - self.lines.len();
        for _ in 0..removed {
            if self.base > 0 {
                self.base -= 1;
                continue;
            }
            self.row = self.row.saturating_sub(1);
            if self.lines.len() < rows {
                self.lines.push(Item::blank(columns, false));
            }
        }
        self.saved_line = self.saved_line.saturating_sub(removed);
    }

    /// Goes from the bottom to the top, as the original does, because blank rows below the cursor
    /// make room for lines that wrap above it.
    fn narrow(&mut self, columns: usize, rows: usize, most: usize, ring_start: usize) {
        let mut lines = std::mem::take(&mut self.lines);
        // How many of the lines from before are left. The others made room.
        let mut left = lines.len();
        let mut added = 0;
        // The newest group first.
        let mut groups: Vec<Group> = vec![];
        let mut end = lines.len();
        while end > 0 {
            let mut start = end - 1;
            while lines[start].continues && start > 0 {
                start -= 1;
            }
            let mut group = lines.split_off(start);
            group.truncate(left.saturating_sub(start));
            end = start;
            if group.is_empty() {
                continue;
            }
            let fits = group.len() == 1 && group[0].length() <= columns;
            if fits || (start..start + group.len()).contains(&self.line()) {
                groups.push(Group {
                    old: group.len(),
                    lines: group,
                });
                continue;
            }

            let cells = join(&group, self.columns);
            let mut made = cut(&cells, columns);
            // The original writes over the old lines and blanks only one cell after what it wrote,
            // so the background of the old cells shows after it.
            for ((line, length), old) in made.iter_mut().zip(&group) {
                let start = *length + 1;
                if start < columns {
                    line.cells[start..].copy_from_slice(&old.cells[start..columns]);
                }
            }
            let mut made: Vec<Item> = made.into_iter().map(|(line, _)| line).collect();
            let more = made.len().saturating_sub(group.len());
            made.resize(made.len().max(group.len()), Item::blank(columns, true));
            made[0].continues = group[0].continues;
            groups.push(Group {
                lines: made,
                old: group.len(),
            });
            added += more;

            let used = if self.base == 0 && self.row + 1 != left {
                self.row
            } else {
                left
            };
            let gone = (used + more).saturating_sub(most);
            for _ in 0..more.saturating_sub(gone) {
                if self.base == 0 && self.row < rows - 1 {
                    self.row += 1;
                    left -= 1;
                    drop_newest(&mut groups);
                } else if self.base == 0 || self.base < most.min(left + added) - rows {
                    self.base += 1;
                }
            }
            self.saved_line = (self.saved_line + more).min(self.base + rows - 1);
        }
        let count: usize = groups.iter().map(|group| group.lines.len()).sum();
        let gone = count.saturating_sub(most);
        let mut wrong = 0;
        let mut end = 0;
        self.lines = vec![];
        for group in groups.into_iter().rev() {
            let old = end + group.old;
            end += group.lines.len();
            if (old..end).contains(&gone) {
                wrong = gone - old;
            }
            self.lines.extend(group.lines);
        }
        // The original goes on with the new lines of a text when there is no place left at the top.
        // They come out at the other end of its ring, over the newest lines.
        for before in 1..=wrong.min(ring_start) {
            self.lines[count - before] = self.lines[gone - before].clone();
        }
        self.lines.drain(..gone);
        self.lost_lines += gone;
    }
}

/// The lines of one text.
#[derive(Debug)]
struct Group {
    lines: Vec<Item>,
    /// How many of them were there before. The rest is new, and comes after them.
    old: usize,
}

/// Drops the newest line of those that were there before. The original adds the new ones only at
/// the end, so it can drop the middle of a text.
fn drop_newest(groups: &mut [Group]) {
    if let Some(group) = groups.iter_mut().find(|group| group.old > 0) {
        group.old -= 1;
        group.lines.remove(group.old);
    }
}

/// The cells of text that runs over several lines, without the gaps that wide characters left.
fn join(group: &[Item], columns: usize) -> Vec<Square> {
    let mut cells = vec![];
    for (index, line) in group.iter().enumerate() {
        let length = match group.get(index + 1) {
            None => line.length(),
            Some(next) if next.is_wide(0) && !has_content(&line.cells[columns - 1]) => columns - 1,
            Some(_) => columns,
        };
        cells.extend_from_slice(&line.cells[..length]);
    }
    cells
}

/// Cuts cells into lines, but no wide character in two. Also tells how many cells each got.
fn cut(cells: &[Square], columns: usize) -> Vec<(Item, usize)> {
    let mut lines: Vec<(Item, usize)> = vec![];
    let mut rest = cells;
    while !rest.is_empty() {
        let mut end = columns.min(rest.len());
        if end == columns && rest[end - 1].is_wide() {
            end -= 1;
        }
        let (now, later) = rest.split_at(end);
        let mut cells = now.to_vec();
        cells.resize(columns, Square::default());
        let continues = !lines.is_empty();
        lines.push((Item { cells, continues }, end));
        rest = later;
    }
    lines
}
