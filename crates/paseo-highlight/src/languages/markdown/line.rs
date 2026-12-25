use std::ops::Range;
use std::rc::Rc;

use super::elements::ElementId;
use super::*;

/// A line of the file. Columns count a tab as up to four.
pub struct Line {
    file: Rc<[u16]>,
    range: Range<usize>,
    /// Where the marks of the blocks around end, and the column.
    pub base: usize,
    pub base_column: usize,
    /// How many of the open blocks go on in this line.
    pub depth: usize,
    /// Marks of the blocks around, such as `>`.
    pub marks: Vec<ElementId>,
    /// The first place that is not blank after the base, its column and what is there.
    pub place: usize,
    pub column: usize,
    pub next: i32,
}

impl Line {
    pub fn new(file: Rc<[u16]>) -> Self {
        Self {
            file,
            range: 0..0,
            base: 0,
            base_column: 0,
            depth: 0,
            marks: Vec::new(),
            place: 0,
            column: 0,
            next: -1,
        }
    }

    pub fn text(&self) -> &[u16] {
        &self.file[self.range.clone()]
    }

    /// Where the line starts and ends in the file.
    pub fn start(&self) -> usize {
        self.range.start
    }

    pub fn end(&self) -> usize {
        self.range.end
    }

    pub fn length(&self) -> usize {
        self.range.len()
    }

    pub fn is_empty(&self) -> bool {
        self.place == self.length()
    }

    pub fn at(&self, place: usize) -> i32 {
        at(self.text(), place)
    }

    pub fn skip_blanks(&self, place: usize) -> usize {
        skip_blanks(self.text(), place)
    }

    pub fn reset(&mut self, range: Range<usize>) {
        self.range = range;
        self.base = 0;
        self.base_column = 0;
        self.place = 0;
        self.column = 0;
        self.depth = 1;
        self.marks.clear();
        self.go_on();
    }

    /// Finds the first place after the base that is not blank.
    fn go_on(&mut self) {
        let place = self.skip_blanks(self.base);
        self.column = self.column_at(place, self.place, self.column);
        self.place = place;
        self.next = self.at(place);
    }

    /// The same, if the base moved.
    pub fn forward(&mut self) {
        if self.base > self.place {
            self.go_on();
        }
    }

    pub fn move_base(&mut self, to: usize) {
        self.base = to;
        self.base_column = self.column_at(to, self.place, self.column);
    }

    pub fn move_base_to_column(&mut self, column: usize) {
        self.base_column = column;
        self.base = self.find_column(column);
    }

    /// The column of a place, counted on from another one.
    pub fn column_at(&self, to: usize, from: usize, column: usize) -> usize {
        (from..to).fold(column, |column, place| self.after(column, place))
    }

    fn after(&self, column: usize, place: usize) -> usize {
        let is_tab = self.at(place) == TAB;
        column + if is_tab { 4 - column % 4 } else { 1 }
    }

    pub fn find_column(&self, wanted: usize) -> usize {
        let mut column = 0;
        let mut place = 0;
        while place < self.length() && column < wanted {
            column = self.after(column, place);
            place += 1;
        }
        place
    }

    /// The line without the marks of the blocks around. Spaces take their place.
    pub fn without_marks(&self) -> impl Iterator<Item = u16> {
        let base = if self.base_column == 0 { 0 } else { self.base };
        let blanks = std::iter::repeat_n(u16::from(b' '), base);
        blanks.chain(self.text()[base.min(self.length())..].iter().copied())
    }

    fn count(&self, c: i32) -> usize {
        let rest = &self.text()[self.place.min(self.length())..];
        let same = rest.iter().take_while(|unit| i32::from(**unit) == c);
        same.count()
    }

    /// Where the mark of a block of code ends, if there is one.
    pub fn fence(&self) -> Option<usize> {
        let is_fence = [ch('`'), ch('~')].contains(&self.next);
        let end = self.place + Some(self.count(self.next)).filter(|size| is_fence && *size >= 3)?;
        let has_tick = self.text()[end..]
            .iter()
            .any(|unit| i32::from(*unit) == ch('`'));
        (self.next != ch('`') || !has_tick).then_some(end)
    }

    /// How long the mark of a quote is, with the space after it.
    pub fn quote(&self) -> Option<usize> {
        let has_space = self.at(self.place + 1) == SPACE;
        (self.next == ch('>')).then_some(1 + usize::from(has_space))
    }

    pub fn heading(&self) -> Option<usize> {
        let size = Some(self.count(ch('#'))).filter(|size| (1..=6).contains(size))?;
        [-1, SPACE]
            .contains(&self.at(self.place + size))
            .then_some(size)
    }

    /// Whether the line only has three or more of one of these characters.
    pub fn is_rule(&self) -> bool {
        let rest = self.text()[self.place..]
            .iter()
            .map(|unit| i32::from(*unit));
        let marks = rest.clone().filter(|c| *c == self.next).count();
        [ch('*'), ch('-'), ch('_')].contains(&self.next)
            && marks >= 3
            && rest.into_iter().all(|c| c == self.next || is_blank(c))
    }

    /// Where the line under a heading ends, if this is one.
    pub fn underline(&self) -> Option<usize> {
        let is_mark = [ch('-'), ch('=')].contains(&self.next);
        if !is_mark || self.column >= self.base_column + 4 {
            return None;
        }
        let end = self.place + self.count(self.next);
        (self.skip_blanks(end) == self.length()).then_some(end)
    }

    /// The column where the text of a list's item starts, after its mark.
    pub fn item_column(&self, place: usize) -> usize {
        let after = self.column_at(place, self.place, self.column);
        let text = self.column_at(self.skip_blanks(place), place, after);
        if text >= after + 5 { after + 1 } else { text }
    }
}
