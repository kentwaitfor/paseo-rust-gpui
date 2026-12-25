use std::ops::Range;
use std::rc::Rc;

/// What a tokenizer found.
#[derive(Clone, Copy, Debug, Default)]
pub(super) struct Token {
    pub start: usize,
    pub value: Option<u16>,
    pub end: usize,
    /// A second meaning of the same text.
    pub extended: Option<u16>,
    /// Up to where the tokenizer looked.
    pub look_ahead: usize,
    pub mask: u32,
    pub context: u32,
}

/// The code as tokenizers see it, with a place in it. If only some parts of the code are read, it seems as if
/// nothing were between them.
pub struct Input {
    text: Rc<[u16]>,
    pub(super) ranges: Vec<Range<usize>>,
    range: usize,
    pub pos: usize,
    /// The next unit, or -1 at the end.
    pub next: i32,
    pub(super) end: usize,
    pub(super) token: Token,
    /// The name that a tokenizer found somewhere, so that it need not look there again.
    pub found: Option<(usize, Rc<str>)>,
}

impl Input {
    /// `ranges` are in order, don't touch each other, and there is at least one.
    pub(super) fn new(text: Rc<[u16]>, ranges: Vec<Range<usize>>) -> Self {
        let (pos, end) = (ranges[0].start, ranges[ranges.len() - 1].end);
        let next = if pos < end { i32::from(text[pos]) } else { -1 };
        Self {
            text,
            ranges,
            range: 0,
            pos,
            next,
            end,
            token: Token::default(),
            found: None,
        }
    }

    /// The place `offset` units from here. At the end of a part it is that end if `before`, and otherwise the
    /// start of the next part.
    fn resolve(&self, offset: isize, before: bool) -> Option<usize> {
        let mut index = self.range;
        let mut range = &self.ranges[index];
        let mut pos = self.pos as isize + offset;
        while pos < range.start as isize {
            let earlier = &self.ranges[index.checked_sub(1)?];
            index -= 1;
            pos -= range.start as isize - earlier.end as isize;
            range = earlier;
        }
        while if before {
            pos > range.end as isize
        } else {
            pos >= range.end as isize
        } {
            let later = self.ranges.get(index + 1)?;
            index += 1;
            pos += later.start as isize - range.end as isize;
            range = later;
        }
        Some(pos as usize)
    }

    /// The closest place that is in one of the parts, not before `pos`.
    pub(super) fn clip(&self, pos: usize) -> usize {
        let range = self.ranges.iter().find(|range| range.end > pos);
        range.map_or(self.end, |range| pos.max(range.start))
    }

    fn looked_at(&mut self, pos: usize) {
        self.token.look_ahead = self.token.look_ahead.max(pos + 1);
    }

    /// The unit `offset` from here, or -1 outside the code.
    pub fn peek(&mut self, offset: isize) -> i32 {
        let Some(pos) = self.resolve(offset, false) else {
            return -1;
        };
        self.looked_at(pos);
        self.unit(pos)
    }

    fn unit(&self, pos: usize) -> i32 {
        self.text.get(pos).map_or(-1, |unit| i32::from(*unit))
    }

    /// Goes on by one unit and returns the new [`next`](Self::next).
    pub fn advance(&mut self) -> i32 {
        self.advance_by(1)
    }

    pub fn advance_by(&mut self, mut count: usize) -> i32 {
        while self.pos + count >= self.ranges[self.range].end {
            if self.range == self.ranges.len() - 1 {
                self.pos = self.end;
                self.next = -1;
                return self.next;
            }
            count -= self.ranges[self.range].end - self.pos;
            self.range += 1;
            self.pos = self.ranges[self.range].start;
        }
        self.pos += count;
        self.looked_at(self.pos);
        self.next = self.unit(self.pos);
        self.next
    }

    /// Accepts a token that ends here.
    pub fn accept(&mut self, term: u16) {
        self.accept_at(term, 0);
    }

    /// Accepts a token that ends `offset` units from here.
    pub fn accept_at(&mut self, term: u16, offset: isize) {
        let end = if offset == 0 {
            Some(self.pos)
        } else {
            self.resolve(offset, true)
        };
        // Lezer fails here if the end is outside the code, as when Nix ends with an open text and a backslash.
        if let Some(end) = end.filter(|end| *end >= self.token.start) {
            self.accept_to(term, end);
        }
    }

    /// Accepts a token that ends at `end`, counted from the start of the code.
    pub fn accept_to(&mut self, term: u16, end: usize) {
        self.token.value = Some(term);
        self.token.end = end;
    }

    /// Goes to `pos` to look around, without a token.
    pub(super) fn go_to(&mut self, pos: usize) {
        if self.pos == pos {
            return;
        }
        self.pos = pos;
        if pos == self.end {
            self.range = self.ranges.len() - 1;
            self.next = -1;
            return;
        }
        while pos < self.ranges[self.range].start && self.range > 0 {
            self.range -= 1;
        }
        while pos >= self.ranges[self.range].end && self.range + 1 < self.ranges.len() {
            self.range += 1;
        }
        self.next = self.unit(pos);
    }

    /// Goes to `pos` to read a token there.
    pub(super) fn start_token(&mut self, pos: usize) {
        self.token = Token {
            start: pos,
            end: self.token.end,
            look_ahead: pos + 1,
            ..Token::default()
        };
        self.go_to(pos);
    }

    /// Whether one more unit follows, and where.
    pub(super) fn after_next(&self) -> Option<usize> {
        self.resolve(1, false)
    }

    pub fn read(&self, from: usize, to: usize) -> String {
        let parts = self
            .ranges
            .iter()
            .filter(|range| range.start < to && range.end > from);
        let units: Vec<u16> = parts
            .flat_map(|range| &self.text[range.start.max(from)..range.end.min(to)])
            .copied()
            .collect();
        String::from_utf16_lossy(&units)
    }
}
