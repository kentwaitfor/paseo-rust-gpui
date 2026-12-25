//! Finds the blocks of a document, line by line.

use std::collections::HashMap;

use super::blocks::{Block, BlockKind, Container};
use super::html::HtmlBlock;
use super::links::{self, Destination};
use super::tables;
use super::text::*;
use super::tree::{Admonition, Task};

/// From this indentation on, a line is code.
const CODE_INDENT: usize = 4;

/// What the links with a label lead to.
pub type Definitions = HashMap<Vec<u32>, Defined>;

pub struct Defined {
    pub destination: Destination,
    /// The size of its label in the source.
    pub label_size: usize,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum LineKind {
    #[default]
    Blank,
    Rule,
    Heading,
    Underline,
    TableUnderline,
    IndentedCode,
    FencedCode,
    Html,
    Text,
    Table,
}

#[derive(Clone, Copy, Debug, Default)]
struct Analysis {
    kind: LineKind,
    /// The level of a heading, or the columns of a table.
    data: usize,
    starts_block: bool,
    line: Line,
}

/// The mark of a quote or of a list's item.
#[derive(Clone, Copy, Debug, Default)]
struct Mark {
    /// `>`, `-`, `+`, `*`, `.` or `)`.
    ch: u8,
    start: u32,
    mark_indent: usize,
    contents_indent: usize,
    task: Option<Task>,
    admonition: Option<Admonition>,
    /// The index of the block that opened its list.
    list: usize,
}

impl Mark {
    fn is_quote(&self) -> bool {
        self.ch == b'>'
    }

    fn is_numbered(&self) -> bool {
        matches!(self.ch, b'.' | b')')
    }

    /// Whether `next` is another item of the same list.
    fn goes_on_with(&self, next: &Self) -> bool {
        !next.is_quote() && next.ch == self.ch && next.mark_indent <= self.contents_indent
    }

    /// Takes the space after the mark, which leaves the indentation of what is in it.
    fn take_space(&mut self, indent: usize, is_empty: bool) -> usize {
        if is_empty {
            self.contents_indent += 1;
            indent
        } else if indent <= CODE_INDENT {
            self.contents_indent += indent;
            0
        } else {
            self.contents_indent += 1;
            indent - 1
        }
    }
}

struct Reader<'a> {
    text: &'a [u8],
    blocks: Vec<Block>,
    /// Whether lines can still be added to the last block.
    is_open: bool,
    containers: Vec<Mark>,
    definitions: Definitions,
    fence_length: usize,
    html: Option<HtmlBlock>,
    /// The last line was empty and makes its list loose, if the list goes on.
    loosens_list: bool,
    item_starts_with_two_blanks: bool,
}

pub fn blocks(text: &[u8]) -> (Vec<Block>, Definitions) {
    let mut reader = Reader {
        text,
        blocks: Vec::new(),
        is_open: false,
        containers: Vec::new(),
        definitions: HashMap::new(),
        fence_length: 0,
        html: None,
        loosens_list: false,
        item_starts_with_two_blanks: false,
    };
    let mut pivot = Analysis::default();
    let mut off = 0;
    while off < text.len() {
        let (line, next) = reader.analyze(off, &pivot);
        reader.process(line, &mut pivot);
        off = next;
    }
    reader.end_block();
    reader.leave_containers(0);
    (reader.blocks, reader.definitions)
}

impl Reader<'_> {
    fn is_line_end(&self, off: usize) -> bool {
        self.text.get(off).is_none_or(|c| is_newline(*c))
    }

    fn is(&self, off: usize, c: u8) -> bool {
        self.text.get(off) == Some(&c)
    }

    fn run(&self, off: usize, is_part: impl Fn(u8) -> bool) -> usize {
        off + self.text[off..].iter().take_while(|c| is_part(**c)).count()
    }

    /// The width of the space at `beg`, if it starts at the column `total`, and where it ends.
    fn indentation(&self, total: usize, beg: usize) -> (usize, usize) {
        let mut column = total;
        let mut off = beg;
        while let Some(c) = self.text.get(off).filter(|c| is_blank(**c)) {
            column = if *c == b'\t' {
                (column + 4) & !3
            } else {
                column + 1
            };
            off += 1;
        }
        (column - total, off)
    }

    fn is_rule(&self, beg: usize) -> Option<usize> {
        let mark = self.text[beg];
        let end = self.run(beg, |c| c == mark || is_blank(c));
        let marks = self.text[beg..end].iter().filter(|c| **c == mark).count();
        (marks >= 3 && self.is_line_end(end)).then_some(end)
    }

    /// The level of a heading, and where its text starts.
    fn heading(&self, beg: usize) -> Option<(usize, usize)> {
        let end = self.run(beg, |c| c == b'#');
        let level = end - beg;
        let is_heading = level <= 6 && (self.is_line_end(end) || is_blank(self.text[end]));
        is_heading.then(|| (level, self.run(end, is_blank)))
    }

    fn underline(&self, beg: usize) -> Option<(usize, usize)> {
        let mark = self.text[beg];
        let end = self.run(self.run(beg, |c| c == mark), is_blank);
        self.is_line_end(end)
            .then_some((if mark == b'=' { 1 } else { 2 }, end))
    }

    fn opening_fence(&mut self, beg: usize) -> Option<usize> {
        let mark = self.text[beg];
        let end = self.run(beg, |c| c == mark);
        if end - beg < 3 {
            return None;
        }
        self.fence_length = end - beg;
        let line_end = self.run(end, |c| !is_newline(c));
        let has_tick = mark == b'`' && self.text[end..line_end].contains(&b'`');
        (!has_tick).then_some(line_end)
    }

    /// Whether the line at `beg` closes the fence, and how far it was read.
    fn closing_fence(&self, mark: u8, beg: usize) -> (bool, usize) {
        let end = self.run(beg, |c| c == mark);
        if end - beg < self.fence_length {
            return (false, end);
        }
        let end = self.run(end, is_blank);
        (self.is_line_end(end), end)
    }

    fn mark(&self, indent: usize, beg: usize) -> Option<(Mark, usize)> {
        let ch = *self.text.get(beg).filter(|_| indent < CODE_INDENT)?;
        let is_free = |off: usize| self.is_line_end(off) || is_blank(self.text[off]);
        let mut mark = Mark {
            ch,
            mark_indent: indent,
            contents_indent: indent + 1,
            ..Mark::default()
        };
        if ch == b'>' || matches!(ch, b'-' | b'+' | b'*') && is_free(beg + 1) {
            return Some((mark, beg + 1));
        }
        let mut off = beg;
        while off < beg + 9
            && let Some(digit) = self.text.get(off).filter(|c| c.is_ascii_digit())
        {
            mark.start = mark.start * 10 + u32::from(digit - b'0');
            off += 1;
        }
        mark.ch = *self
            .text
            .get(off)
            .filter(|c| off > beg && matches!(c, b'.' | b')') && is_free(off + 1))?;
        mark.contents_indent += off - beg;
        Some((mark, off + 1))
    }

    /// Whether the document ends with an item of a list that has nothing in it. md4c looks at the last eight bytes
    /// of its blocks for this. If a line is there, it takes a part of the line's place for the kind of a block.
    fn ends_with_item(&self) -> bool {
        const ITEM: usize = 4;
        let Some(last) = self.blocks.last().filter(|_| !self.is_open) else {
            return false;
        };
        match (last.lines.last(), &last.kind) {
            (Some(line), BlockKind::Code { .. } | BlockKind::Html) => line.end & 0xff == ITEM,
            (Some(line), _) => line.beg & 0xff == ITEM,
            (None, BlockKind::Open(Container::Item(_)) | BlockKind::Close(Container::Item(_))) => {
                self.blocks.len() > 1
            }
            _ => false,
        }
    }

    /// Finds out what a line is, opens and closes the lists and quotes around it, and returns where the next starts.
    fn analyze(&mut self, beg: usize, pivot: &Analysis) -> (Analysis, usize) {
        let mut pivot = *pivot;
        let loosens_list = self.loosens_list;
        let mut line = Analysis::default();
        let (mut parents, mut brothers, mut children) = (0, 0, 0);
        let mut mark = Mark::default();
        let (mut indent, mut off) = self.indentation(0, beg);
        let mut total = indent;
        line.line.beg = off;

        // Which of the open lists and quotes go on in this line?
        while let Some(container) = self.containers.get(parents) {
            if container.is_quote() && indent < CODE_INDENT && self.is(off, b'>') {
                total += 1;
                (indent, off) = self.indentation(total, off + 1);
                total += indent;
                indent = indent.saturating_sub(1);
                line.line.beg = off;
            } else if !container.is_quote() && indent >= container.contents_indent {
                indent -= container.contents_indent;
            } else {
                break;
            }
            parents += 1;
        }
        if self.is_line_end(off) {
            // An empty line needs no space to be in a list.
            while self
                .containers
                .get(parents)
                .is_some_and(|container| !container.is_quote())
            {
                parents += 1;
            }
        }

        let kind = loop {
            let is_inside = parents == self.containers.len();
            let is_first = brothers + children == 0;
            if pivot.kind == LineKind::FencedCode {
                line.line.beg = off;
                if indent < CODE_INDENT {
                    let (closes, end) = self.closing_fence(self.text[pivot.line.beg], off);
                    off = end;
                    if closes {
                        self.loosens_list = false;
                        break LineKind::Blank;
                    }
                }
                if is_inside {
                    indent = indent.saturating_sub(pivot.line.indent);
                    break LineKind::FencedCode;
                }
            }
            if pivot.kind == LineKind::Html
                && let Some(html) = self.html
            {
                if !is_inside {
                    self.html = None;
                } else {
                    let (ends, end) = html.ends_in(self.text, off);
                    off = end;
                    if ends {
                        self.html = None;
                        if html.ends_with_empty_line() {
                            indent = 0;
                            break LineKind::Blank;
                        }
                    }
                    break LineKind::Html;
                }
            }
            if self.is_line_end(off) {
                if pivot.kind == LineKind::IndentedCode && is_inside {
                    indent = indent.saturating_sub(CODE_INDENT);
                    self.loosens_list = false;
                    break LineKind::IndentedCode;
                }
                let is_in_item =
                    is_first && parents > 0 && !self.containers[parents - 1].is_quote();
                self.loosens_list = is_in_item;
                // An item can start with one empty line, but not with two.
                if is_in_item && self.ends_with_item() {
                    self.item_starts_with_two_blanks = true;
                }
                break LineKind::Blank;
            }
            if std::mem::take(&mut self.item_starts_with_two_blanks)
                && is_first
                && is_inside
                && parents > 0
                && !self.containers[parents - 1].is_quote()
                && self.ends_with_item()
            {
                parents -= 1;
                let around = parents
                    .checked_sub(1)
                    .map_or(0, |index| self.containers[index].contents_indent);
                indent = total.saturating_sub(around);
            }
            self.loosens_list = false;
            let is_inside = parents == self.containers.len();

            let c = self.text[off];
            if indent < CODE_INDENT
                && pivot.kind == LineKind::Text
                && matches!(c, b'=' | b'-')
                && is_inside
                && let Some((level, end)) = self.underline(off)
            {
                line.data = level;
                off = end;
                break LineKind::Underline;
            }
            if indent < CODE_INDENT
                && matches!(c, b'-' | b'_' | b'*')
                && let Some(end) = self.is_rule(off)
            {
                off = end;
                break LineKind::Rule;
            }
            // Another item of a list that is open?
            if !is_inside
                && is_first
                && let Some((next, end)) = self.mark(indent, off)
                && self.containers[parents].goes_on_with(&next)
            {
                mark = next;
                pivot = Analysis::default();
                total += mark.contents_indent - mark.mark_indent;
                (indent, off) = self.indentation(total, end);
                total += indent;
                line.line.beg = off;
                indent = mark.take_space(indent, self.is_line_end(off));
                let brother = &mut self.containers[parents];
                brother.mark_indent = mark.mark_indent;
                brother.contents_indent = mark.contents_indent;
                brothers += 1;
                continue;
            }
            if indent >= CODE_INDENT && pivot.kind != LineKind::Text {
                indent -= CODE_INDENT;
                break LineKind::IndentedCode;
            }
            if let Some((next, end)) = self.mark(indent, off) {
                mark = next;
                off = end;
                let is_in_text = pivot.kind == LineKind::Text && is_inside;
                let cannot_start = is_in_text
                    && (self.is_line_end(off) && !mark.is_quote()
                        || mark.is_numbered() && mark.start != 1);
                if !cannot_start {
                    total += mark.contents_indent - mark.mark_indent;
                    (indent, off) = self.indentation(total, off);
                    total += indent;
                    line.line.beg = off;
                    indent = mark.take_space(indent, self.is_line_end(off));
                    if is_first {
                        pivot = Analysis::default();
                    }
                    if children == 0 {
                        self.leave_containers(parents + brothers);
                    }
                    children += 1;
                    self.containers.push(mark);
                    continue;
                }
            }
            if pivot.kind == LineKind::Table && is_inside {
                break LineKind::Table;
            }
            if indent < CODE_INDENT
                && self.is(off, b'#')
                && let Some((level, start)) = self.heading(off)
            {
                line.data = level;
                line.line.beg = start;
                off = start;
                break LineKind::Heading;
            }
            if indent < CODE_INDENT
                && (self.is(off, b'`') || self.is(off, b'~'))
                && let Some(end) = self.opening_fence(off)
            {
                off = end;
                line.starts_block = true;
                break LineKind::FencedCode;
            }
            if self.is(off, b'<') {
                let html = HtmlBlock::starting_at(self.text, off);
                self.html =
                    html.filter(|html| *html != HtmlBlock::Other || pivot.kind != LineKind::Text);
                if let Some(html) = self.html {
                    let (ends, end) = html.ends_in(self.text, off);
                    off = end;
                    if ends {
                        self.html = None;
                    }
                    line.starts_block = true;
                    break LineKind::Html;
                }
            }
            if pivot.kind == LineKind::Text
                && is_inside
                && matches!(self.text.get(off), Some(b'|' | b'-' | b':'))
                && self.is_open
                && self
                    .blocks
                    .last()
                    .is_some_and(|block| block.lines.len() == 1)
                && let Some((columns, end)) = tables::columns(self.text, off)
            {
                line.data = columns;
                off = end;
                break LineKind::TableUnderline;
            }
            if pivot.kind == LineKind::Text && is_first {
                parents = self.containers.len();
            }
            if !is_first
                && self
                    .containers
                    .last()
                    .is_some_and(|container| !container.is_quote())
            {
                let start = off
                    + self.text[off..]
                        .iter()
                        .take(3)
                        .take_while(|c| is_blank(**c))
                        .count();
                if let [b'[', state @ (b'x' | b'X' | b' '), b']', rest @ ..] = &self.text[start..]
                    && rest.first().is_none_or(|c| is_blank(*c) || is_newline(*c))
                {
                    let item = if children > 0 {
                        self.containers.last_mut()
                    } else {
                        None
                    };
                    let task = if *state == b' ' {
                        Task::Open
                    } else {
                        Task::Done
                    };
                    item.unwrap_or(&mut mark).task = Some(task);
                    off = self.run(start + 3, is_whitespace);
                    line.line.beg = off;
                }
            }
            break LineKind::Text;
        };
        line.kind = kind;
        line.line.indent = indent;

        off = self.run(off, |c| !is_newline(c));
        line.line.end = off;
        let trim = |line: Line, is_part: fn(u8) -> bool| {
            let rest = self.text[line.beg..line.end].iter().rev();
            line.end - rest.take_while(|c| is_part(**c)).count()
        };
        if kind == LineKind::Heading {
            let end = trim(
                Line {
                    end: trim(line.line, is_blank),
                    ..line.line
                },
                |c| c == b'#',
            );
            if end == line.line.beg || is_blank(self.text[end - 1]) {
                line.line.end = end;
            }
        }
        if !matches!(
            kind,
            LineKind::IndentedCode | LineKind::FencedCode | LineKind::Html
        ) {
            line.line.end = trim(line.line, is_blank);
        }
        off += usize::from(self.is(off, b'\r'));
        off += usize::from(self.is(off, b'\n'));

        if loosens_list
            && kind != LineKind::Blank
            && let Some(container) = (parents + brothers)
                .checked_sub(1)
                .map(|index| self.containers[index])
            && !container.is_quote()
            && let BlockKind::Open(
                Container::Bullets { is_loose } | Container::Numbers { is_loose, .. },
            ) = &mut self.blocks[container.list].kind
        {
            *is_loose = true;
        }
        if children == 0 {
            self.leave_containers(parents + brothers);
        }
        if brothers > 0 {
            let before = self.containers[parents].task;
            self.push(BlockKind::Close(Container::Item(before)));
            self.push(BlockKind::Open(Container::Item(mark.task)));
            self.containers[parents].task = mark.task;
        }
        if children > 0 {
            self.find_admonition(&mut line);
            self.enter_containers(children);
        }
        (line, off)
    }

    /// Turns the new quote into an admonition, if the line is a tag such as `[!note]`.
    fn find_admonition(&mut self, line: &mut Analysis) {
        let Line { beg, end, .. } = line.line;
        let tag = self.text[beg..end]
            .strip_prefix(b"[!")
            .and_then(|tag| tag.strip_suffix(b"]"));
        if let Some(tag) = tag.filter(|_| line.kind == LineKind::Text)
            && let Some(container) = self
                .containers
                .last_mut()
                .filter(|container| container.is_quote())
            && let Some(kind) = Admonition::ALL
                .iter()
                .find(|kind| kind.name().as_bytes().eq_ignore_ascii_case(tag))
        {
            container.admonition = Some(*kind);
            line.kind = LineKind::Blank;
        }
    }

    fn push(&mut self, kind: BlockKind) {
        self.end_block();
        self.blocks.push(Block {
            kind,
            lines: Vec::new(),
        });
    }

    fn quote(mark: &Mark) -> Container {
        mark.admonition
            .map_or(Container::Quote, Container::Admonition)
    }

    fn list(mark: &Mark) -> Container {
        if mark.is_numbered() {
            Container::Numbers {
                start: mark.start,
                is_loose: false,
            }
        } else {
            Container::Bullets { is_loose: false }
        }
    }

    fn enter_containers(&mut self, count: usize) {
        for index in self.containers.len() - count..self.containers.len() {
            let mark = self.containers[index];
            if mark.is_quote() {
                self.push(BlockKind::Open(Self::quote(&mark)));
            } else {
                self.end_block();
                self.containers[index].list = self.blocks.len();
                self.push(BlockKind::Open(Self::list(&mark)));
                self.push(BlockKind::Open(Container::Item(mark.task)));
            }
        }
    }

    fn leave_containers(&mut self, keep: usize) {
        while self.containers.len() > keep
            && let Some(mark) = self.containers.pop()
        {
            if mark.is_quote() {
                self.push(BlockKind::Close(Self::quote(&mark)));
            } else {
                self.push(BlockKind::Close(Container::Item(mark.task)));
                self.push(BlockKind::Close(Self::list(&mark)));
            }
        }
    }

    /// Adds a line to the blocks. `pivot` is the line that the current block started with.
    fn process(&mut self, mut line: Analysis, pivot: &mut Analysis) {
        if line.kind == LineKind::Blank {
            self.end_block();
            *pivot = Analysis::default();
            return;
        }
        if line.starts_block {
            self.end_block();
        }
        match line.kind {
            LineKind::Rule | LineKind::Heading => {
                self.end_block();
                self.start_block(&line);
                self.end_block();
                *pivot = Analysis::default();
                return;
            }
            LineKind::Underline => {
                let block = self.blocks.last_mut().expect("an underline follows text");
                block.kind = BlockKind::Heading {
                    level: line.data as u8,
                    has_underline: true,
                };
                block.lines.push(line.line);
                self.end_block();
                if self.is_open {
                    // The lines above were definitions, so the underline starts a paragraph.
                    line.kind = LineKind::Text;
                    *pivot = line;
                } else {
                    *pivot = Analysis::default();
                }
                return;
            }
            LineKind::TableUnderline => {
                let block = self.blocks.last_mut().expect("an underline follows text");
                block.kind = BlockKind::Table { columns: line.data };
                block.lines.push(line.line);
                pivot.kind = LineKind::Table;
                return;
            }
            _ => {}
        }
        if line.kind != pivot.kind {
            self.end_block();
        }
        if self.is_open {
            let block = self.blocks.last_mut().expect("a block is open");
            block.lines.push(line.line);
        } else {
            self.start_block(&line);
            *pivot = line;
        }
    }

    fn start_block(&mut self, line: &Analysis) {
        let kind = match line.kind {
            LineKind::Rule => BlockKind::Rule,
            LineKind::Heading => BlockKind::Heading {
                level: line.data as u8,
                has_underline: false,
            },
            LineKind::FencedCode => BlockKind::Code { fenced: true },
            LineKind::IndentedCode => BlockKind::Code { fenced: false },
            LineKind::Html => BlockKind::Html,
            _ => BlockKind::Paragraph,
        };
        self.blocks.push(Block {
            kind,
            lines: vec![line.line],
        });
        self.is_open = true;
    }

    fn end_block(&mut self) {
        if !self.is_open {
            return;
        }
        let block = self.blocks.last_mut().expect("a block is open");
        let has_underline = matches!(
            block.kind,
            BlockKind::Heading {
                has_underline: true,
                ..
            }
        );
        if block.kind == BlockKind::Paragraph || has_underline {
            let mut taken = 0;
            while taken < block.lines.len()
                && let Some(found) = links::definition(self.text, &block.lines[taken..])
            {
                taken += found.lines;
                let defined = Defined {
                    destination: found.destination,
                    label_size: found.label.len(),
                };
                self.definitions
                    .entry(label_key(&found.label))
                    .or_insert(defined);
            }
            block.lines.drain(..taken);
            if block.lines.is_empty() {
                self.blocks.pop();
                self.is_open = false;
                return;
            }
        }
        if has_underline {
            if block.lines.len() == 1 {
                block.kind = BlockKind::Paragraph;
                return;
            }
            block.lines.pop();
        }
        self.is_open = false;
    }
}
