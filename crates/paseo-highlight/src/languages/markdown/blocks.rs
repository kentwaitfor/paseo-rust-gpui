use std::rc::Rc;

use super::elements::{Element, ElementId, Elements};
use super::inline;
use super::leaf::{Definition, Leaf};
use super::line::Line;
use super::nodes::{Kind, NODES};
use super::*;
use crate::lezer::{Outline, ReadTree, Tree};
use crate::stream::{Pattern, pattern::regex};

/// A block that others are in.
struct Around {
    kind: Kind,
    /// The width of the mark of a list's item, or the last character of the marks in a list.
    value: usize,
    end: usize,
}

/// Reads a file, one block of text at a time.
pub struct Markdown {
    file: Rc<[u16]>,
    line: Line,
    /// Whether there are no more lines. The current one is empty then.
    is_at_end: bool,
    open: Vec<Around>,
    /// The elements of the current block, and of the marks before it.
    elements: Elements,
    outline: Outline,
    stop_at: Option<usize>,
}

/// What a rule for blocks did.
enum Block {
    /// It is another block.
    No,
    /// It opened a block that others can be in, and the rest of the line comes next.
    Opened,
    /// It read all of the block.
    Read,
}

/// Where a block of HTML ends.
#[derive(Clone, Copy, PartialEq, Eq)]
enum HtmlEnd {
    EmptyLine,
    Text(&'static str),
    /// The closing tag of something that is not HTML.
    Tag,
}

const COMMENT_END: HtmlEnd = HtmlEnd::Text("-->");
const INSTRUCTION_END: HtmlEnd = HtmlEnd::Text("?>");

impl HtmlEnd {
    fn is_in(self, line: &[u16]) -> bool {
        match self {
            HtmlEnd::EmptyLine => line.iter().all(|unit| [9, 32].contains(unit)),
            HtmlEnd::Text(end) => {
                let end: Vec<u16> = end.encode_utf16().collect();
                line.windows(end.len()).any(|units| units == end)
            }
            HtmlEnd::Tag => {
                let pattern = regex!(i r"^<\/(?:script|pre|style)>");
                (0..line.len()).any(|at| line[at] == 60 && pattern.find(&line[at..]).is_some())
            }
        }
    }
}

/// How blocks of HTML start and end. The last kind can't end a paragraph.
fn html_blocks() -> [(&'static Pattern, HtmlEnd); 7] {
    [
        (regex!(i r"^<(?:script|pre|style)(?:\s|>|$)"), HtmlEnd::Tag),
        (regex!(r"^\s*<!--"), COMMENT_END),
        (regex!(r"^\s*<\?"), INSTRUCTION_END),
        (regex!(r"^\s*<![A-Z]"), HtmlEnd::Text(">")),
        (regex!(r"^\s*<!\[CDATA\["), HtmlEnd::Text("]]>")),
        (
            regex!(i r"^\s*<\/?(?:address|article|aside|base|basefont|blockquote|body|caption|center|col|colgroup|dd|details|dialog|dir|div|dl|dt|fieldset|figcaption|figure|footer|form|frame|frameset|h1|h2|h3|h4|h5|h6|head|header|hr|html|iframe|legend|li|link|main|menu|menuitem|nav|noframes|ol|optgroup|option|p|param|section|source|summary|table|tbody|td|tfoot|th|thead|title|tr|track|ul)(?:\s|\/?>|$)"),
            HtmlEnd::EmptyLine,
        ),
        (
            regex!(i r#"^\s*(?:<\/[a-z][\w-]*\s*>|<[a-z][\w-]*(\s+[a-z:_][\w-.]*(?:\s*=\s*(?:[^\s"'=<>`]+|'[^']*'|"[^"]*"))?)*\s*>)\s*$"#),
            HtmlEnd::EmptyLine,
        ),
    ]
}

impl Markdown {
    pub fn new(file: Rc<[u16]>) -> Self {
        let mut markdown = Self {
            line: Line::new(Rc::clone(&file)),
            file,
            is_at_end: false,
            open: vec![Around {
                kind: Kind::Document,
                value: 0,
                end: 0,
            }],
            elements: Elements::default(),
            outline: Outline::new(&NODES, Kind::Document as u16),
            stop_at: None,
        };
        markdown.read_line(0);
        markdown
    }

    fn read_line(&mut self, start: usize) {
        let rest = &self.file[start..];
        let length = rest.iter().position(|unit| i32::from(*unit) == NEW_LINE);
        self.line.reset(start..start + length.unwrap_or(rest.len()));
        while self.line.depth < self.open.len() {
            let goes_on = self.skip_mark(self.line.depth);
            self.line.forward();
            if !goes_on {
                break;
            }
            self.line.depth += 1;
        }
    }

    /// Skips the mark of an open block in a new line. Returns whether the block goes on.
    fn skip_mark(&mut self, index: usize) -> bool {
        let line = &mut self.line;
        let Around { kind, value, .. } = self.open[index];
        match kind {
            Kind::Blockquote => {
                if line.next != ch('>') {
                    return false;
                }
                let place = line.start() + line.place;
                line.marks
                    .push(self.elements.add(Kind::QuoteMark, place, place + 1));
                let has_space = is_blank(line.at(line.place + 1));
                line.move_base(line.place + 1 + usize::from(has_space));
                self.open[index].end = line.end();
                true
            }
            Kind::ListItem => {
                let column = line.base_column + value;
                if line.column < column && line.next > -1 {
                    return false;
                }
                line.move_base_to_column(column);
                true
            }
            Kind::BulletList | Kind::OrderedList => {
                let item = self.open.get(index + 1);
                if line.is_empty()
                    || item.is_some_and(|item| line.column >= item.value + line.base_column)
                {
                    return true;
                }
                if line.column >= line.base_column + 4 {
                    return false;
                }
                let is_bullets = kind == Kind::BulletList;
                let size = if is_bullets {
                    self.bullet(false).filter(|_| !self.line.is_rule())
                } else {
                    self.number(false)
                };
                size.is_some_and(|size| self.mark(size) == value)
            }
            _ => true,
        }
    }

    /// The last character of a mark here with this size.
    fn mark(&self, size: usize) -> usize {
        self.line.at(self.line.place + size - 1) as usize
    }

    /// Goes to the next line, or to an empty one at the end of the file. Returns whether there is one.
    fn next_line(&mut self) -> bool {
        let end = self.line.end();
        if end >= self.file.len() {
            self.is_at_end = true;
            self.read_line(end);
            return false;
        }
        self.read_line(end + 1);
        true
    }

    /// Goes to the next line, if there is one and it belongs to the same blocks.
    fn next_line_inside(&mut self) -> bool {
        self.next_line() && self.line.depth >= self.open.len()
    }

    /// Where the line before this one ends.
    fn line_end_before(&self) -> usize {
        self.line.start() - usize::from(!self.is_at_end)
    }

    fn is_in(&self, kind: Kind) -> bool {
        self.open.iter().any(|around| around.kind == kind)
    }

    /// The size of a mark for a list. `breaks` says that it would end a paragraph, for which it needs more.
    fn bullet(&self, breaks: bool) -> Option<usize> {
        let line = &self.line;
        let after = line.at(line.place + 1);
        ([ch('-'), ch('+'), ch('*')].contains(&line.next)
            && (after == -1 || is_blank(after))
            && (!breaks
                || self.is_in(Kind::BulletList)
                || line.skip_blanks(line.place + 2) < line.length()))
        .then_some(1)
    }

    fn number(&self, breaks: bool) -> Option<usize> {
        let line = &self.line;
        let rest = &line.text()[line.place..];
        let digits = rest
            .iter()
            .take_while(|unit| is_digit(i32::from(**unit)))
            .count();
        let end = line.place + digits;
        let after = line.at(end + 1);
        let is_number = (1..=9).contains(&digits)
            && [ch('.'), ch(')')].contains(&line.at(end))
            && (after == -1 || is_blank(after));
        let is_one = digits == 1 && line.next == ch('1');
        let can_break =
            self.is_in(Kind::OrderedList) || is_one && line.skip_blanks(end + 1) < line.length();
        (is_number && (!breaks || can_break)).then_some(digits + 1)
    }

    fn html(&self, breaks: bool) -> Option<HtmlEnd> {
        if self.line.next != ch('<') {
            return None;
        }
        let rest = &self.line.text()[self.line.place..];
        let kinds = html_blocks();
        let kinds = &kinds[..kinds.len() - usize::from(breaks)];
        let found = kinds.iter().find(|(start, _)| start.find(rest).is_some());
        found.map(|(_, end)| *end)
    }

    /// Whether this line ends a paragraph before it.
    fn ends_paragraph(&self) -> bool {
        let line = &self.line;
        line.heading().is_some()
            || line.fence().is_some()
            || line.quote().is_some()
            || self.bullet(true).is_some()
            || self.number(true).is_some()
            || self.is_rule(true)
            || self.html(true).is_some()
    }

    fn is_rule(&self, breaks: bool) -> bool {
        let line = &self.line;
        // It can also be the line under a heading.
        let is_underline = breaks
            && line.next == ch('-')
            && line.underline().is_some()
            && line.depth == self.open.len();
        line.is_rule() && !is_underline
    }

    /// Opens a block that starts `start` units into the line.
    fn open(&mut self, kind: Kind, start: usize, value: usize) {
        self.outline.open(kind as u16, self.line.start() + start);
        self.open.push(Around {
            kind,
            value,
            end: self.line.end(),
        });
    }

    fn close(&mut self) {
        if let Some(around) = self.open.pop() {
            self.outline.close(around.end);
        }
    }

    fn add(&mut self, kind: Kind, from: usize, to: usize, elements: &[ElementId]) {
        let records = self.elements.records(elements);
        self.outline.add(&records, kind as u16, from..to);
    }

    /// Adds a block of text, with the marks of the blocks around that are between its lines.
    fn add_leaf(&mut self, leaf: &Leaf, kind: Kind, end: usize, mut elements: Vec<ElementId>) {
        self.elements.insert_marks(&mut elements, &leaf.marks);
        self.add(kind, leaf.start, end, &elements);
    }

    /// Adds code. It goes on in the last element, if that ends where it starts.
    fn add_code(&mut self, elements: &mut Vec<ElementId>, from: usize, to: usize) {
        if let Some(last) = elements.last() {
            let last = self.elements.get_mut(*last);
            if last.to == from && last.kind == Kind::CodeText {
                last.to = to;
                return;
            }
        }
        elements.push(self.elements.add(Kind::CodeText, from, to));
    }

    fn block(&mut self) -> Block {
        if self.line.column >= self.line.base_column + 4 {
            self.indented_code();
            return Block::Read;
        }
        let place = self.line.start() + self.line.place;
        if let Some(end) = self.line.fence() {
            self.fenced_code(end);
            return Block::Read;
        }
        if let Some(size) = self.line.quote() {
            self.open(Kind::Blockquote, self.line.place, 0);
            self.add(Kind::QuoteMark, place, place + 1, &[]);
            self.line.move_base(self.line.place + size);
            return Block::Opened;
        }
        if self.is_rule(false) {
            self.next_line();
            self.add(Kind::HorizontalRule, place, self.line_end_before(), &[]);
            return Block::Read;
        }
        for (kind, size) in [
            (Kind::BulletList, self.bullet(false)),
            (Kind::OrderedList, self.number(false)),
        ] {
            let Some(size) = size else { continue };
            if self.open.last().is_some_and(|around| around.kind != kind) {
                self.open(kind, self.line.base, self.mark(size));
            }
            let column = self.line.item_column(self.line.place + size);
            let width = column - self.line.base_column;
            self.open(Kind::ListItem, self.line.base, width);
            self.add(Kind::ListMark, place, place + size, &[]);
            self.line.move_base_to_column(column);
            return Block::Opened;
        }
        if let Some(size) = self.line.heading() {
            self.heading(size);
            return Block::Read;
        }
        if let Some(end) = self.html(false) {
            self.html_block(end);
            return Block::Read;
        }
        Block::No
    }

    fn indented_code(&mut self) {
        let column = self.line.base_column + 4;
        let from = self.line.start() + self.line.find_column(column);
        let mut to = self.line.end();
        let mut elements = Vec::new();
        // What comes with empty lines, which are only code if more follows.
        let mut waiting = Vec::new();
        self.add_code(&mut elements, from, to);
        while self.next_line_inside() {
            let start = self.line.start();
            if self.line.is_empty() {
                self.add_code(&mut waiting, start - 1, start);
                waiting.extend(&self.line.marks);
                continue;
            }
            if self.line.column < column {
                break;
            }
            for element in std::mem::take(&mut waiting) {
                let &Element { kind, from, to, .. } = self.elements.get(element);
                if kind == Kind::CodeText {
                    self.add_code(&mut elements, from, to);
                } else {
                    elements.push(element);
                }
            }
            self.add_code(&mut elements, start - 1, start);
            elements.extend(&self.line.marks);
            to = self.line.end();
            let code = start + self.line.find_column(self.line.base_column + 4);
            if code < to {
                self.add_code(&mut elements, code, to);
            }
        }
        waiting.retain(|element| self.elements.get(*element).kind != Kind::CodeText);
        waiting.append(&mut self.line.marks);
        self.line.marks = waiting;
        self.add(Kind::CodeBlock, from, to, &elements);
    }

    fn fenced_code(&mut self, fence_end: usize) {
        let line = &self.line;
        let (start, mark, size) = (line.start(), line.next, fence_end - line.place);
        let from = start + line.place;
        let info = line.skip_blanks(fence_end);
        let info_end = skip_blanks_back(line.text(), line.length(), info);
        let mut elements = vec![self.elements.add(Kind::CodeMark, from, from + size)];
        if info < info_end {
            let info = self
                .elements
                .add(Kind::CodeInfo, start + info, start + info_end);
            elements.push(info);
        }
        let (mut is_first, mut is_empty) = (true, true);
        while self.next_line_inside() {
            let line = &self.line;
            let (start, end) = (line.start(), line.end());
            let mut place = line.place;
            if line.column < line.base_column + 4 {
                while line.at(place) == mark {
                    place += 1;
                }
            }
            if place - line.place >= size && line.skip_blanks(place) == line.length() {
                let marks = start + line.place..start + place;
                elements.extend(&line.marks);
                if is_empty && !is_first {
                    self.add_code(&mut elements, start - 1, start);
                }
                elements.push(self.elements.add(Kind::CodeMark, marks.start, marks.end));
                self.next_line();
                break;
            }
            let code = start + line.base;
            if !is_first {
                self.add_code(&mut elements, start - 1, start);
                is_empty = false;
            }
            elements.extend(&self.line.marks);
            if code < end {
                self.add_code(&mut elements, code, end);
                is_empty = false;
            }
            is_first = false;
        }
        self.add(Kind::FencedCode, from, self.line_end_before(), &elements);
    }

    fn heading(&mut self, size: usize) {
        const KINDS: [Kind; 6] = [
            Kind::ATXHeading1,
            Kind::ATXHeading2,
            Kind::ATXHeading3,
            Kind::ATXHeading4,
            Kind::ATXHeading5,
            Kind::ATXHeading6,
        ];
        let line = &self.line;
        let (place, text) = (line.place, line.text());
        let from = line.start() + place;
        let end = skip_blanks_back(text, text.len(), place);
        let marks = text[place..end].iter().rev();
        let marks = marks
            .take_while(|unit| i32::from(**unit) == ch('#'))
            .count();
        let mut after = end - marks;
        if after == end || after == place || !is_blank(line.at(after - 1)) {
            after = text.len();
        }
        let mut elements = vec![self.elements.add(Kind::HeaderMark, from, from + size)];
        let inner = text.get(place + size + 1..after).unwrap_or_default();
        elements.extend(inline::read(&mut self.elements, inner, from + size + 1));
        if after < text.len() {
            let start = self.line.start();
            let mark = self
                .elements
                .add(Kind::HeaderMark, start + after, start + end);
            elements.push(mark);
        }
        self.add(KINDS[size - 1], from, self.line.end(), &elements);
        self.next_line();
    }

    fn html_block(&mut self, end: HtmlEnd) {
        let from = self.line.start() + self.line.place;
        let mut elements = Vec::new();
        let mut has_end = end != HtmlEnd::EmptyLine;
        while !end.is_in(self.line.text()) && self.next_line() {
            if self.line.depth < self.open.len() {
                has_end = false;
                break;
            }
            elements.extend(&self.line.marks);
        }
        if has_end {
            self.next_line();
        }
        let kind = match end {
            COMMENT_END => Kind::CommentBlock,
            INSTRUCTION_END => Kind::ProcessingInstructionBlock,
            _ => Kind::HTMLBlock,
        };
        self.add(kind, from, self.line_end_before(), &elements);
    }

    /// Reads a paragraph, or what looks like one at first.
    fn leaf(&mut self) {
        let start = self.line.start() + self.line.place;
        let mut leaf = Leaf {
            start,
            text: self.line.text()[self.line.place..].to_vec(),
            marks: Vec::new(),
            definition: None,
        };
        if at(&leaf.text, 0) == ch('[') {
            let mut definition = Definition::new(start);
            let is_open = definition.advance(&mut self.elements, &leaf.text).is_some();
            leaf.definition = is_open.then_some(definition);
        }
        while self.next_line() && !self.line.is_empty() {
            if self.line.column < self.line.base_column + 4 && self.ends_paragraph() {
                break;
            }
            let length = leaf.text.len();
            leaf.text.push(NEW_LINE as u16);
            leaf.text.extend(self.line.without_marks());
            if let Some(mut definition) = leaf.definition.take() {
                match definition.advance(&mut self.elements, &leaf.text) {
                    Some(Some(end)) => {
                        let elements = definition.elements;
                        return self.add_leaf(&leaf, Kind::LinkReference, start + end, elements);
                    }
                    Some(None) => leaf.definition = Some(definition),
                    None => {}
                }
            }
            let is_inside = self.line.depth >= self.open.len();
            if let Some(end) = self.line.underline().filter(|_| is_inside) {
                let is_first = self.line.next == ch('=');
                let place = self.line.start();
                let mark = (place + self.line.place, place + end);
                self.next_line();
                let text = &leaf.text[..length];
                let mut elements = inline::read(&mut self.elements, text, start);
                elements.push(self.elements.add(Kind::HeaderMark, mark.0, mark.1));
                let kind = if is_first {
                    Kind::SetextHeading1
                } else {
                    Kind::SetextHeading2
                };
                return self.add_leaf(&leaf, kind, self.line_end_before(), elements);
            }
            leaf.marks.extend(&self.line.marks);
        }
        let end = start + leaf.text.len();
        let definition = leaf.definition.take();
        if let Some(definition) = definition.filter(|definition| definition.is_whole(&leaf.text)) {
            return self.add_leaf(&leaf, Kind::LinkReference, end, definition.elements);
        }
        let elements = inline::read(&mut self.elements, &leaf.text, start);
        self.add_leaf(&leaf, Kind::Paragraph, end, elements);
    }

    /// Closes the blocks that end before this line, and adds its marks to the ones they belong to.
    fn close_ended(&mut self) {
        let mut marks = std::mem::take(&mut self.line.marks).into_iter().peekable();
        loop {
            let ended = (self.line.depth < self.open.len())
                .then(|| self.open.last())
                .flatten()
                .map(|around| around.end);
            let is_in =
                |mark: &ElementId| ended.is_none_or(|end| self.elements.get(*mark).from < end);
            let mut belonging = Vec::new();
            while let Some(mark) = marks.next_if(is_in) {
                belonging.push(mark);
            }
            for mark in belonging {
                let &Element { kind, from, to, .. } = self.elements.get(mark);
                self.add(kind, from, to, &[]);
            }
            if ended.is_none() {
                return;
            }
            self.close();
        }
    }

    fn finish(&mut self) -> Tree {
        while self.open.len() > 1 {
            self.close();
        }
        self.outline.close(self.line.start());
        self.outline.take()
    }
}

impl ReadTree for Markdown {
    /// Reads one block.
    fn advance(&mut self) -> Option<Tree> {
        if self.stop_at.is_some_and(|end| self.line.start() > end) {
            return Some(self.finish());
        }
        loop {
            self.close_ended();
            if !self.line.is_empty() {
                break;
            }
            if !self.next_line() {
                return Some(self.finish());
            }
        }
        loop {
            match self.block() {
                Block::Read => break,
                Block::Opened => self.line.forward(),
                Block::No => {
                    self.leaf();
                    break;
                }
            }
        }
        None
    }

    fn stop_at(&mut self, pos: usize) {
        self.stop_at = Some(pos);
    }
}
