//! Tables.

use std::collections::BTreeMap;

use super::{
    code::Code,
    document::TAB_SIZE,
    token::{Event, Inside, Kind, Token, TokenId},
    tokenizer::{Shared, Tokenizer},
};

/// The first two lines of a table, or a further row.
pub async fn table(t: &Tokenizer) -> bool {
    let before = t
        .events
        .borrow()
        .iter()
        .rev()
        .map(|&event| t.shared.kind(event))
        .find(|kind| !matches!(kind, Kind::LineEnding | Kind::LinePrefix));
    if !matches!(before, Some(Kind::TableHead | Kind::TableRow)) {
        return head(t).await;
    }
    if t.is_lazy_line() {
        return false;
    }
    t.enter(Kind::TableRow);
    loop {
        let code = t.peek().await;
        if code.ends_line() {
            t.exit();
            return true;
        }
        part(t, code).await;
    }
}

/// A part of a row: a divider, spaces, or a word of a cell.
async fn part(t: &Tokenizer, code: Code) {
    if code.ascii() == b'|' {
        t.mark(Kind::TableCellDivider);
    } else if code.is_space() {
        t.space(Kind::Whitespace, None).await;
    } else {
        t.enter(Kind::Data);
        loop {
            let code = t.peek().await;
            if code.is_end() || code.ascii() == b'|' || code.is_line_ending_or_space() {
                break;
            }
            t.consume();
            if code.ascii() == b'\\' && matches!(t.peek().await.ascii(), b'\\' | b'|') {
                t.consume();
            }
        }
        t.exit();
    }
}

async fn head(t: &Tokenizer) -> bool {
    t.enter(Kind::TableHead);
    t.enter(Kind::TableRow);
    let mut cells = 0;
    let mut parts = 0;
    let mut starts_cell = false;
    if t.peek().await.ascii() != b'|' {
        starts_cell = true;
        parts += 1;
    }
    loop {
        let code = t.peek().await;
        if code.is_end() {
            return false;
        }
        if code.is_line_ending() {
            break;
        }
        if !code.is_space() {
            parts += 1;
            if starts_cell {
                starts_cell = false;
                cells += 1;
            }
            starts_cell |= code.ascii() == b'|';
        }
        part(t, code).await;
    }
    if parts < 2 {
        return false;
    }
    t.exit();
    t.mark(Kind::LineEnding);
    t.peek().await;
    !t.is_lazy_line() && delimiters(t, cells).await
}

/// The line under the first row, which must have as many cells.
async fn delimiters(t: &Tokenizer, cells: usize) -> bool {
    t.enter(Kind::TableDelimiterRow);
    t.space(Kind::LinePrefix, Some(TAB_SIZE - 1)).await;
    let mut found = 0;
    let mut is_table = false;
    if !matches!(t.peek().await.ascii(), b'-' | b':' | b'|') {
        return false;
    }
    loop {
        if t.peek().await.ascii() == b'|' {
            is_table = true;
            t.mark(Kind::TableCellDivider);
            t.space(Kind::Whitespace, None).await;
        }
        let code = t.peek().await;
        if !code.ends_line() {
            if !matches!(code.ascii(), b'-' | b':') {
                return false;
            }
            found += 1;
            if code.ascii() == b':' {
                is_table = true;
                t.mark(Kind::TableDelimiterMarker);
            }
            if t.peek().await.ascii() != b'-' {
                return false;
            }
            t.enter(Kind::TableDelimiterFiller);
            let code = t.consume_while(|code| code.ascii() == b'-').await;
            t.exit();
            if code.ascii() == b':' {
                is_table = true;
                t.mark(Kind::TableDelimiterMarker);
            }
            t.space(Kind::Whitespace, None).await;
        }
        let code = t.peek().await;
        if code.ends_line() {
            if !is_table || cells != found {
                return false;
            }
            t.exit();
            t.exit();
            return true;
        }
        if code.ascii() != b'|' {
            return false;
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Row {
    Head,
    Delimiters,
    Body,
}

/// Where a cell is among the events, or 0 for what is not there.
#[derive(Clone, Copy, Default)]
struct Cell {
    /// Ends the cell before.
    previous_end: usize,
    start: usize,
    content_start: usize,
    content_end: usize,
}

/// Events to add at a place, after some that go away.
#[derive(Default)]
struct Edit {
    removed: usize,
    added: Vec<Event>,
}

struct Edits<'a> {
    events: &'a [Event],
    shared: &'a Shared,
    edits: BTreeMap<usize, Edit>,
}

impl Edits<'_> {
    fn add(&mut self, at: usize, enter: bool, token: TokenId) {
        let stream = self.events[0].stream;
        self.edits.entry(at).or_default().added.push(Event {
            enter,
            token,
            stream,
        });
    }

    fn enter(&mut self, at: usize, kind: Kind) -> TokenId {
        let start = self.shared.point(self.events[at]);
        let token = self.shared.add(Token::new(kind, start, start));
        self.add(at, true, token);
        token
    }

    fn end(&self, token: TokenId, at: usize) {
        let end = self.shared.point(self.events[at]);
        self.shared.set(token, |token| token.end = end);
    }

    fn cell(
        &mut self,
        cell: Cell,
        row: Row,
        row_end: Option<usize>,
        previous: Option<TokenId>,
    ) -> Option<TokenId> {
        if cell.previous_end != 0 {
            let previous = previous.expect("there is a cell before");
            self.end(previous, cell.previous_end);
            self.add(cell.previous_end, false, previous);
        }
        let kind = if row == Row::Delimiters {
            Kind::TableDelimiter
        } else {
            Kind::TableCell
        };
        let token = self.enter(cell.start, kind);
        if cell.content_start != 0 {
            let content = self.enter(cell.content_start, Kind::TableContent);
            self.end(content, cell.content_end);
            if row != Row::Delimiters {
                let end = self.shared.end(self.events[cell.content_end].token);
                self.shared
                    .set(self.events[cell.content_start].token, |token| {
                        token.end = end;
                        token.kind = Kind::Chunk(Inside::Text);
                    });
                if cell.content_end > cell.content_start + 1 {
                    self.edits
                        .entry(cell.content_start + 1)
                        .or_default()
                        .removed += cell.content_end - cell.content_start - 1;
                }
            }
            self.add(cell.content_end + 1, false, content);
        }
        let Some(row_end) = row_end else {
            return Some(token);
        };
        self.end(token, row_end);
        self.add(row_end, false, token);
        None
    }

    fn table_end(&mut self, index: usize, table: TokenId, body: Option<TokenId>) {
        for token in body.into_iter().chain([table]) {
            self.end(token, index);
            self.add(index + 1, false, token);
        }
    }
}

/// Puts tokens for tables and cells around the rows and the words in them.
pub fn resolve(events: &mut Vec<Event>, shared: &Shared) {
    let mut edits = Edits {
        events,
        shared,
        edits: BTreeMap::new(),
    };
    let mut before_first_divider = true;
    let mut row = None;
    let mut last = Cell::default();
    let mut cell = Cell::default();
    let mut after_head = false;
    let mut table_end = 0;
    let mut table = None;
    let mut body = None;
    let mut current = None;
    for (index, &event) in events.iter().enumerate() {
        let kind = shared.kind(event);
        let is_content = matches!(
            kind,
            Kind::Data | Kind::TableDelimiterMarker | Kind::TableDelimiterFiller
        );
        match (event.enter, kind) {
            (true, Kind::TableHead) => {
                after_head = false;
                if table_end != 0 {
                    edits.table_end(table_end, table.expect("a table is open"), body.take());
                    table_end = 0;
                }
                table = Some(edits.enter(index, Kind::Table));
            }
            (true, Kind::TableRow | Kind::TableDelimiterRow) => {
                before_first_divider = true;
                current = None;
                last = Cell::default();
                cell = Cell {
                    start: index + 1,
                    ..Cell::default()
                };
                if std::mem::take(&mut after_head) {
                    body = Some(edits.enter(index, Kind::TableBody));
                }
                row = Some(match kind {
                    Kind::TableDelimiterRow => Row::Delimiters,
                    _ if body.is_some() => Row::Body,
                    _ => Row::Head,
                });
            }
            (true, _) if is_content => {
                let Some(row) = row else { continue };
                before_first_divider = false;
                if cell.content_start == 0 {
                    if last.start != 0 {
                        cell.previous_end = cell.start;
                        current = edits.cell(last, row, None, current);
                        last = Cell::default();
                    }
                    cell.content_start = index;
                }
            }
            (true, Kind::TableCellDivider) => {
                if !std::mem::take(&mut before_first_divider) {
                    if last.start != 0 {
                        cell.previous_end = cell.start;
                        current =
                            edits.cell(last, row.expect("dividers are in rows"), None, current);
                    }
                    last = cell;
                    cell = Cell {
                        previous_end: last.start,
                        start: index,
                        ..Cell::default()
                    };
                }
            }
            (false, Kind::TableHead) => {
                after_head = true;
                table_end = index;
            }
            (false, Kind::TableRow | Kind::TableDelimiterRow) => {
                table_end = index;
                let kind = row.take().expect("the row was entered");
                if last.start != 0 {
                    cell.previous_end = cell.start;
                    current = edits.cell(last, kind, Some(index), current);
                } else if cell.start != 0 {
                    current = edits.cell(cell, kind, Some(index), current);
                }
            }
            (false, _) if is_content && row.is_some() => cell.content_end = index,
            _ => {}
        }
    }
    if table_end != 0 {
        edits.table_end(table_end, table.expect("a table is open"), body);
    }
    let mut changed = Vec::with_capacity(events.len() * 2);
    let mut from = 0;
    for (at, edit) in std::mem::take(&mut edits.edits) {
        changed.extend_from_slice(&events[from..at]);
        changed.extend(edit.added);
        from = at + edit.removed;
    }
    changed.extend_from_slice(&events[from..]);
    *events = changed;
}
