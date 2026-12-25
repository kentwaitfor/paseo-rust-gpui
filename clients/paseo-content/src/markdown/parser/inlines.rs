//! Finds emphasis, links and the like in the lines of a block, and writes them into the tree.
//!
//! First all characters that can mean something are collected as marks. Then the marks that belong together are
//! found, one kind after another, and last the text is written with what the marks stand for.

use super::Breaks;
use super::lines::Definitions;
use super::links::{self, Destination};
use super::text::*;
use super::tree::{Builder, Kind, Target};

/// Longer runs of backticks don't start code.
const MAX_TICKS: usize = 32;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Sign {
    Escape,
    Star,
    Underscore,
    Tilde,
    Dollar,
    /// One is the border of a table's cell, and two are a spoiler.
    Pipe,
    Code,
    Entity,
    EntityEnd,
    /// `<` and `>` around an address.
    Angle {
        is_mail: bool,
    },
    Bracket,
    Image,
    BracketEnd,
    /// Addresses without brackets are found by the `@`, the `:` or the first `.` in them.
    Mail,
    Url,
    Www,
    /// Keeps a place for a mark that may be needed later.
    Reserve,
    End,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum State {
    /// It is just text, unless its other half is found.
    #[default]
    Open,
    /// It stands for something by itself.
    Alone,
    /// The start of something, and where its end is.
    Starts(usize),
    Ends(usize),
}

#[derive(Clone, Copy, Debug)]
struct Mark {
    sign: Sign,
    beg: usize,
    end: usize,
    state: State,
    can_open: bool,
    can_close: bool,
    /// The length of a run of `*` or `_` before parts of it were used, modulo three.
    length: usize,
    /// The mark that was open before this one, or the next bracket or cell border to look at.
    next: Option<usize>,
    /// The other bracket.
    partner: usize,
    /// There are brackets in these brackets.
    has_nested: bool,
    /// Where a link leads, as an index.
    destination: usize,
}

impl Mark {
    fn is_resolved(&self) -> bool {
        self.state != State::Open
    }

    fn holds(&self, off: usize) -> bool {
        self.beg <= off && off < self.end
    }
}

/// The marks that wait for their other half, by kind. Emphasis has twelve lists for the rule of three.
#[derive(Default)]
struct Waiting([Option<usize>; 16]);

const TILDES: usize = 12;
const DOLLARS: usize = 13;
const PIPES: usize = 14;
const BRACKETS: usize = 15;

/// The list for emphasis. `is_both` is for marks that can also be an end.
fn emphasis_list(sign: Sign, is_both: bool, length: usize) -> usize {
    usize::from(sign == Sign::Underscore) * 6 + usize::from(is_both) * 3 + length
}

/// Which signs to look at in one go through the marks.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Pass {
    Brackets,
    Emphasis,
    Addresses,
}

impl Pass {
    fn has(self, sign: Sign) -> bool {
        match self {
            Self::Brackets => matches!(sign, Sign::Bracket | Sign::Image | Sign::BracketEnd),
            Self::Emphasis => matches!(
                sign,
                Sign::Entity
                    | Sign::Star
                    | Sign::Underscore
                    | Sign::Dollar
                    | Sign::Pipe
                    | Sign::Tilde
            ),
            Self::Addresses => matches!(sign, Sign::Mail | Sign::Url | Sign::Www),
        }
    }
}

/// How the parts of an address without brackets are read.
struct Segment {
    is_backwards: bool,
    /// What is between two parts, such as the dots of a host's name.
    divider: Option<u8>,
    /// What can be between two letters.
    joiners: &'static [u8],
}

pub struct Inlines<'a> {
    text: &'a [u8],
    breaks: Breaks,
    definitions: Definitions,
    /// How much the definitions may still add, because a few of them could be used very often.
    output_left: usize,
    /// How far addresses were searched in vain.
    searched: usize,
    marks: Vec<Mark>,
    waiting: Waiting,
    destinations: Vec<Destination>,
}

impl<'a> Inlines<'a> {
    pub fn new(text: &'a [u8], breaks: Breaks, definitions: Definitions) -> Self {
        Self {
            text,
            breaks,
            definitions,
            output_left: 16 * text.len().min(1 << 16),
            searched: 0,
            marks: Vec::new(),
            waiting: Waiting::default(),
            destinations: Vec::new(),
        }
    }

    /// Writes the text of a block.
    pub fn write(&mut self, lines: &[Line], builder: &mut Builder) {
        self.collect(lines, false);
        self.find_links(lines);
        self.find_emphasis(lines, 0..self.marks.len());
        self.write_marks(lines, builder);
    }

    /// Where the cells of a table's row end, each with the pipe after it.
    pub fn cell_bounds(&mut self, line: Line) -> Vec<usize> {
        self.collect(&[line], true);
        self.find_links(&[line]);
        let is_bound = |mark: &&Mark| {
            mark.sign == Sign::Pipe && !mark.is_resolved() && mark.end - mark.beg == 1
        };
        self.marks
            .iter()
            .filter(is_bound)
            .map(|mark| mark.end)
            .collect()
    }

    fn is_space(&self, off: usize) -> bool {
        is_unicode_whitespace(decode(self.text, off).0)
    }

    fn is_sign(&self, off: usize) -> bool {
        is_unicode_punctuation(decode(self.text, off).0)
    }

    fn is_space_before(&self, off: usize) -> bool {
        is_unicode_whitespace(decode_before(self.text, off))
    }

    fn is_sign_before(&self, off: usize) -> bool {
        is_unicode_punctuation(decode_before(self.text, off))
    }

    fn is_one_of(&self, off: usize, set: &[u8]) -> bool {
        self.text.get(off).is_some_and(|c| set.contains(c))
    }

    fn is_alphanumeric(&self, off: usize) -> bool {
        self.text.get(off).is_some_and(u8::is_ascii_alphanumeric)
    }

    fn add(&mut self, sign: Sign, beg: usize, end: usize) -> &mut Mark {
        self.marks.push(Mark {
            sign,
            beg,
            end,
            state: State::Open,
            can_open: false,
            can_close: false,
            length: 0,
            next: None,
            partner: 0,
            has_nested: false,
            destination: 0,
        });
        self.marks.last_mut().expect("a mark was added")
    }

    fn collect(&mut self, lines: &[Line], in_table: bool) {
        self.marks.clear();
        self.destinations.clear();
        let mut ticks = Ticks::default();
        let mut index = 0;
        while index < lines.len() {
            let mut line = lines[index];
            let mut off = line.beg;
            while off < line.end {
                let c = self.text[off];
                let next = self.text.get(off + 1).copied();
                let run = self.text[off..line.end]
                    .iter()
                    .take_while(|other| **other == c)
                    .count();
                off = match c {
                    b'\\'
                        if next.is_some_and(|next| {
                            next.is_ascii_punctuation() || is_newline(next)
                        }) =>
                    {
                        // The last line has no line break to keep.
                        if !next.is_some_and(is_newline) || index + 1 < lines.len() {
                            self.add(Sign::Escape, off, off + 2).state = State::Alone;
                        }
                        off + 2
                    }
                    b'*' | b'_' => {
                        self.collect_emphasis(line, off, run);
                        off + run
                    }
                    b'`' => match ticks.code(self.text, &lines[index..], off, run) {
                        Some([opener, closer]) => {
                            self.add(Sign::Code, opener.0, opener.1);
                            self.add(Sign::Code, closer.0, closer.1);
                            self.join_last();
                            while index + 1 < lines.len() && closer.1 > lines[index].end {
                                index += 1;
                            }
                            line = lines[index];
                            closer.1
                        }
                        None => off + run,
                    },
                    b'&' => {
                        self.add(Sign::Entity, off, off + 1).can_open = true;
                        off + 1
                    }
                    b';' => {
                        if self
                            .marks
                            .last()
                            .is_some_and(|mark| mark.sign == Sign::Entity)
                        {
                            self.add(Sign::EntityEnd, off, off + 1);
                        }
                        off + 1
                    }
                    b'<' => match autolink(self.text, off, lines[lines.len() - 1].end) {
                        Some((end, is_mail)) => {
                            self.add(Sign::Angle { is_mail }, off, off + 1);
                            self.add(Sign::Angle { is_mail }, end - 1, end);
                            self.join_last();
                            end
                        }
                        None => off + 1,
                    },
                    b'!' if off + 1 < line.end && next == Some(b'[') => {
                        self.add(Sign::Image, off + 1, off + 2).can_open = true;
                        off + 2
                    }
                    b'[' => {
                        self.add(Sign::Bracket, off, off + 1).can_open = true;
                        off + 1
                    }
                    b']' => {
                        self.add(Sign::BracketEnd, off, off + 1);
                        off + 1
                    }
                    b'@' => {
                        if off > line.beg
                            && off + 3 < line.end
                            && self.is_alphanumeric(off - 1)
                            && self.is_alphanumeric(off + 1)
                        {
                            self.collect_address(Sign::Mail, line, off, off + 1);
                        }
                        off + 1
                    }
                    b':' => {
                        let before = &self.text[line.beg..off];
                        let is_whole = off + 3 < line.end && self.text[off..].starts_with(b"://");
                        let mut schemes = [b"http".as_slice(), b"https", b"ftp"].into_iter();
                        match schemes.find(|scheme| is_whole && before.ends_with(scheme)) {
                            Some(scheme) => {
                                self.collect_address(Sign::Url, line, off - scheme.len(), off + 3);
                                off + 4
                            }
                            None => off + 1,
                        }
                    }
                    b'.' => {
                        let start = off.wrapping_sub(3);
                        if self.text[line.beg..off].ends_with(b"www")
                            && (start == line.beg
                                || self.is_space_before(start)
                                || self.is_sign_before(start))
                        {
                            self.collect_address(Sign::Www, line, start, off + 1);
                        }
                        off + 1
                    }
                    b'|' if run >= 2 => {
                        let mark = self.add(Sign::Pipe, off, off + 2);
                        (mark.can_open, mark.can_close) = (true, true);
                        off + 2
                    }
                    b'|' => {
                        if in_table {
                            self.add(Sign::Pipe, off, off + 1);
                        }
                        off + 1
                    }
                    b'~' | b'$' => {
                        self.collect_tildes_or_dollars(line, off, run);
                        off + run
                    }
                    _ => off + 1,
                };
            }
            index += 1;
        }
        self.add(Sign::End, self.text.len(), self.text.len()).state = State::Alone;
    }

    fn collect_emphasis(&mut self, line: Line, off: usize, run: usize) {
        let end = off + run;
        // Space is 0, a sign 1 and anything else 2.
        let mut before = match () {
            () if off == line.beg || self.is_space_before(off) => 0,
            () if self.is_sign_before(off) => 1,
            () => 2,
        };
        let mut after = match () {
            () if end == line.end || self.is_space(end) => 0,
            () if self.is_sign(end) => 1,
            () => 2,
        };
        let sign = if self.text[off] == b'*' {
            Sign::Star
        } else {
            Sign::Underscore
        };
        if sign == Sign::Underscore && before == 2 && after == 2 {
            (before, after) = (0, 0);
        }
        if before == 0 && after == 0 {
            return;
        }
        let mark = self.add(sign, off, end);
        mark.can_close = before > 0 && before >= after;
        mark.can_open = after > 0 && after >= before;
        mark.length = run % 3;
        // The run can be split into as many marks as it has characters.
        for off in off + 1..end {
            self.add(Sign::Reserve, off, off);
        }
    }

    fn collect_tildes_or_dollars(&mut self, line: Line, off: usize, run: usize) {
        let end = off + run;
        let is_tilde = self.text[off] == b'~';
        if run > 2 || is_tilde && run != 2 {
            return;
        }
        let is_space_before = off == line.beg || self.is_space_before(off);
        let is_space_after = end >= line.end || self.is_space(end);
        let mut can_open = is_space_before || self.is_sign_before(off);
        let mut can_close = is_space_after || self.is_sign(end);
        if is_tilde {
            can_open &= !is_space_after;
            can_close &= !is_space_before;
        }
        if can_open || can_close {
            let mark = self.add(if is_tilde { Sign::Tilde } else { Sign::Dollar }, off, end);
            (mark.can_open, mark.can_close) = (can_open, can_close);
        }
    }

    /// Adds the mark of an address, and one for its end that knows the line until then.
    fn collect_address(&mut self, sign: Sign, line: Line, beg: usize, end: usize) {
        self.add(sign, beg, end).can_open = true;
        self.add(Sign::Reserve, line.beg, line.end);
    }

    fn join(&mut self, opener: usize, closer: usize) {
        self.marks[opener].state = State::Starts(closer);
        self.marks[closer].state = State::Ends(opener);
    }

    fn join_last(&mut self) {
        let last = self.marks.len() - 1;
        self.join(last - 1, last);
    }

    fn wait(&mut self, list: usize, index: usize) {
        self.marks[index].next = self.waiting.0[list];
        self.waiting.0[list] = Some(index);
    }

    /// Gives up on all marks from this one on, so that no two spans cross.
    fn drop_waiting(&mut self, from: usize) {
        for list in &mut self.waiting.0 {
            while let Some(top) = list.filter(|top| *top >= from) {
                *list = self.marks[top].next;
            }
        }
    }

    fn disable(&mut self, range: std::ops::Range<usize>) {
        for mark in &mut self.marks[range] {
            mark.sign = Sign::Reserve;
            mark.state = State::Open;
        }
    }

    /// Goes through the marks and joins those of this pass. Spans that are joined already are skipped, but not
    /// emphasis if the pass looks for addresses.
    fn analyze(
        &mut self,
        first: usize,
        range: std::ops::Range<usize>,
        pass: Pass,
    ) -> Option<usize> {
        let mut last_end = first;
        let mut brackets = Pairs::default();
        let mut index = range.start;
        while index < range.end {
            let mark = self.marks[index];
            if mark.is_resolved() {
                let is_open_to_all = pass == Pass::Addresses && Pass::Emphasis.has(mark.sign);
                index = match mark.state {
                    State::Starts(end) if !is_open_to_all => end + 1,
                    _ => index + 1,
                };
                continue;
            }
            if !pass.has(mark.sign) || mark.beg < last_end {
                index += 1;
                continue;
            }
            match mark.sign {
                Sign::Bracket | Sign::Image | Sign::BracketEnd => {
                    self.pair_bracket(index, &mut brackets)
                }
                Sign::Entity => self.find_entity(index),
                Sign::Star | Sign::Underscore => self.join_emphasis(index),
                Sign::Tilde => self.join_with_last(index, TILDES),
                Sign::Pipe if mark.end - mark.beg == 2 => self.join_with_last(index, PIPES),
                Sign::Dollar => self.join_dollars(index),
                Sign::Mail | Sign::Url | Sign::Www => self.find_address(index),
                _ => {}
            }
            let mark = self.marks[index];
            match mark.state {
                State::Open => {}
                State::Starts(end) => last_end = self.marks[end].end,
                _ => last_end = mark.end,
            }
            index += 1;
        }
        brackets.first
    }

    /// Pairs the brackets by where they end. Which of them are links is only known when all are paired.
    fn pair_bracket(&mut self, index: usize, pairs: &mut Pairs) {
        if self.marks[index].can_open {
            if let Some(around) = self.waiting.0[BRACKETS] {
                self.marks[around].has_nested = true;
            }
            self.wait(BRACKETS, index);
            return;
        }
        let Some(opener) = self.waiting.0[BRACKETS] else {
            return;
        };
        self.waiting.0[BRACKETS] = self.marks[opener].next.take();
        self.marks[opener].partner = index;
        match pairs.last {
            Some(last) => self.marks[last].next = Some(opener),
            None => pairs.first = Some(opener),
        }
        pairs.last = Some(opener);
    }

    fn find_links(&mut self, lines: &[Line]) {
        self.waiting = Waiting::default();
        let mut pair = self.analyze(lines[0].beg, 0..self.marks.len(), Pass::Brackets);
        let mut last_link = 0..0;
        let mut last_image = 0..0;
        // From the inner ones to the outer ones.
        while let Some(opener) = pair {
            let mut next = self.marks[opener].next;
            pair = next;
            let sign = self.marks[opener].sign;
            if sign == Sign::Reserve {
                continue;
            }
            if sign == Sign::Image {
                self.marks[opener].beg -= 1;
            }
            let beg = self.marks[opener].beg;
            let closer = self.marks[opener].partner;
            let end = self.marks[closer].end;
            // The outer one must not end in the address of the inner one, and links can't be nested.
            if beg < last_link.start && end < last_link.end
                || beg < last_image.start && end < last_image.end
                || beg < last_link.end && sign != Sign::Image
            {
                continue;
            }
            if let Some(destination) = self.destination(lines, opener, closer, &mut next) {
                self.join(opener, closer);
                self.marks[opener].destination = self.destinations.len();
                self.destinations.push(destination);
                let last = if sign == Sign::Image {
                    &mut last_image
                } else {
                    &mut last_link
                };
                *last = beg..self.marks[closer].end;
                self.find_emphasis(lines, opener + 1..closer);
                self.drop_only_address(opener, closer);
            }
            pair = next;
        }
        self.waiting = Waiting::default();
    }

    /// Where the brackets lead, if they are a link or an image. The closing one then also covers what follows.
    fn destination(
        &mut self,
        lines: &[Line],
        opener: usize,
        closer: usize,
        next: &mut Option<usize>,
    ) -> Option<Destination> {
        let (open, close) = (self.marks[opener], self.marks[closer]);
        let after = next
            .map(|index| self.marks[index])
            .filter(|after| after.beg == close.end);
        if let Some(after) = after {
            let after_end = self.marks[after.partner];
            let found = if after_end.beg > close.end + 1 {
                (!after.has_nested).then(|| self.definition(lines, after.beg, after_end.end))
            } else {
                (!open.has_nested).then(|| self.definition(lines, open.beg, close.end))
            };
            let found = found.flatten()?;
            self.marks[closer].end = after_end.end;
            *next = after.next;
            return Some(found);
        }
        if self.text.get(close.end) == Some(&b'(')
            && let Some((destination, end)) = links::inline_destination(self.text, lines, close.end)
        {
            // It is no link if something else, such as code, goes over its end.
            let mut index = closer + 1;
            let mut is_crossed = false;
            while let Some(mark) = self.marks.get(index).filter(|mark| mark.beg < end) {
                index += 1;
                if let State::Starts(last) = mark.state {
                    if self.marks[last].beg >= end {
                        is_crossed = true;
                        break;
                    }
                    index = last + 1;
                }
            }
            if !is_crossed {
                self.marks[closer].end = end;
                self.disable(closer + 1..index);
                return Some(destination);
            }
        }
        if open.has_nested {
            None
        } else {
            self.definition(lines, open.beg, close.end)
        }
    }

    /// Looks up the label in the brackets from `beg` to `end`.
    fn definition(&mut self, lines: &[Line], beg: usize, end: usize) -> Option<Destination> {
        if self.output_left == 0 {
            return None;
        }
        let beg = beg + if self.text[beg] == b'!' { 2 } else { 1 };
        let end = end - 1;
        let line = links::line_at(lines, beg);
        let key = if end > lines[line].end {
            label_key(&links::merge_lines(
                self.text,
                &lines[line..],
                beg,
                end,
                b' ',
            ))
        } else {
            label_key(&self.text[beg..end])
        };
        let found = self.definitions.get(&key)?;
        let destination = &found.destination;
        let size = found.label_size + destination.title.len() + destination.end - destination.beg;
        if size >= self.output_left {
            self.output_left = 0;
            return None;
        }
        self.output_left -= size;
        Some(destination.clone())
    }

    /// An address that is all of a link's text does not become a link of its own.
    fn drop_only_address(&mut self, opener: usize, closer: usize) {
        let first = (opener + 1..closer).find(|index| self.marks[*index].sign != Sign::Reserve);
        let Some(first) = first else { return };
        let (address, last) = (self.marks[first], self.marks[closer - 1]);
        if Pass::Addresses.has(address.sign)
            && address.state == State::Starts(closer - 1)
            && address.beg == self.marks[opener].end
            && last.end == self.marks[closer].beg
        {
            self.disable(first..first + 1);
            self.disable(closer - 1..closer);
        }
    }

    fn find_emphasis(&mut self, lines: &[Line], range: std::ops::Range<usize>) {
        self.analyze(lines[0].beg, range.clone(), Pass::Emphasis);
        self.analyze(lines[0].beg, range, Pass::Addresses);
        self.waiting = Waiting::default();
    }

    fn find_entity(&mut self, index: usize) {
        let end = self
            .marks
            .get(index + 1)
            .filter(|mark| mark.sign == Sign::EntityEnd)
            .map(|mark| mark.end);
        if let Some(end) = end
            && entity_end(self.text, self.marks[index].beg, end).is_some()
        {
            self.join(index, index + 1);
            self.marks[index].end = end;
        }
    }

    /// Makes two marks of one, and returns the second one, which gets the last `count` characters.
    fn split(&mut self, index: usize, count: usize) -> usize {
        let mark = &mut self.marks[index];
        let second = index + (mark.end - mark.beg - count);
        let mut copy = *mark;
        mark.end -= count;
        copy.beg = mark.end;
        self.marks[second] = copy;
        second
    }

    fn join_emphasis(&mut self, index: usize) {
        let mark = self.marks[index];
        let is_both = mark.can_open && mark.can_close;
        if mark.can_close {
            // The rule of three: a mark that can be both does not fit if both lengths add up to three.
            let fits = |both: bool, length: usize| {
                length == 0 || !(both || is_both) || !(length + mark.length).is_multiple_of(3)
            };
            let mut opener: Option<usize> = None;
            for both in [true, false] {
                for length in (0..3).filter(|length| fits(both, *length)) {
                    let top = self.waiting.0[emphasis_list(mark.sign, both, length)];
                    if let Some(top) = top
                        && opener.is_none_or(|opener| self.marks[top].end > self.marks[opener].end)
                    {
                        opener = Some(top);
                    }
                }
            }
            if let Some(mut opener) = opener {
                let open = self.marks[opener];
                let (open_size, close_size) = (open.end - open.beg, mark.end - mark.beg);
                if open_size > close_size {
                    opener = self.split(opener, close_size);
                } else if open_size < close_size {
                    self.split(index, close_size - open_size);
                }
                self.drop_waiting(opener);
                self.join(opener, index);
                return;
            }
        }
        if mark.can_open {
            self.wait(emphasis_list(mark.sign, is_both, mark.length), index);
        }
    }

    /// Joins a mark with the last one of its kind, or lets it wait.
    fn join_with_last(&mut self, index: usize, list: usize) {
        let mark = self.marks[index];
        if mark.can_close
            && let Some(opener) = self.waiting.0[list]
        {
            self.drop_waiting(opener);
            self.join(opener, index);
        } else if mark.can_open {
            self.wait(list, index);
        }
    }

    fn join_dollars(&mut self, index: usize) {
        let mark = self.marks[index];
        if mark.can_close
            && let Some(opener) = self.waiting.0[DOLLARS]
            && self.marks[opener].end - self.marks[opener].beg == mark.end - mark.beg
        {
            self.drop_waiting(opener);
            // Nothing in a formula means anything here.
            self.disable(opener + 1..index);
            self.join(opener, index);
            self.waiting.0[DOLLARS] = None;
        } else if mark.can_open {
            self.wait(DOLLARS, index);
        }
    }

    /// The mark that has something at `off`, looking back from `cursor`. The cursor moves, so that the next search
    /// can start there.
    fn mark_before(&self, cursor: &mut usize, off: usize) -> Option<Mark> {
        loop {
            let mark = self.marks[*cursor];
            if mark.sign != Sign::Reserve && mark.beg <= off {
                if mark.holds(off) && mark.is_resolved() {
                    return Some(mark);
                }
                if mark.end <= off {
                    return None;
                }
            }
            // Nothing is before the first one, so staying there finds the same.
            *cursor = cursor.checked_sub(1)?;
        }
    }

    fn mark_after(&self, cursor: &mut usize, off: usize) -> Option<Mark> {
        while let Some(mark) = self.marks.get(*cursor) {
            if mark.sign != Sign::Reserve && mark.end > off {
                if mark.holds(off) && mark.is_resolved() {
                    return Some(*mark);
                }
                if mark.beg > off {
                    return None;
                }
            }
            *cursor += 1;
        }
        None
    }

    /// Reads one part of an address from `off` towards `end`. Returns where it stops, and how many pieces it has.
    fn address_segment(
        &self,
        mut off: usize,
        end: usize,
        segment: &Segment,
        cursor: &mut usize,
    ) -> Option<(usize, usize)> {
        let back = segment.is_backwards;
        let mut pieces = 0;
        let mut open_brackets = 0;
        let mut is_after_joiner = true;
        let mut is_after_divider = true;
        let mut piece = off;
        while off != end {
            if back {
                off -= 1;
            }
            let c = self.text[off];
            let is_letter = c.is_ascii_alphanumeric();
            if !is_letter && !is_whitespace(c) {
                let mark = if back {
                    self.mark_before(cursor, off)
                } else {
                    self.mark_after(cursor, off)
                };
                if mark.is_some() {
                    off += usize::from(back);
                    break;
                }
            }
            if !back && c == b'(' {
                open_brackets += 1;
            } else if !back && c == b')' {
                if open_brackets == 0 {
                    break;
                }
                open_brackets -= 1;
            }
            if is_letter {
                is_after_joiner = false;
                is_after_divider = false;
            } else if is_after_joiner {
                break;
            } else if segment.joiners.contains(&c) {
                is_after_joiner = true;
            } else if segment.divider == Some(c) {
                if is_after_divider {
                    break;
                }
                is_after_divider = true;
                piece = off;
                pieces += 1;
            } else {
                off += usize::from(back);
                break;
            }
            if !back {
                off += 1;
            }
        }
        if off != piece && (is_after_joiner || is_after_divider) {
            off = if back { off + 1 } else { off - 1 };
        }
        pieces += usize::from(off != piece);
        (open_brackets == 0).then_some((off, pieces))
    }

    /// Finds an address without brackets around the mark, such as `www.example.com`.
    fn find_address(&mut self, index: usize) {
        let Mark {
            sign,
            mut beg,
            mut end,
            ..
        } = self.marks[index];
        let line = self.marks[index + 1].beg..self.marks[index + 1].end;
        let (mut left, mut right) = (index, index);
        if sign == Sign::Mail {
            let name = Segment {
                is_backwards: true,
                divider: None,
                joiners: b".-_+",
            };
            match self.address_segment(beg, line.start, &name, &mut left) {
                Some((start, 1..)) => beg = start,
                _ => return,
            }
        }
        if beg > line.start && !self.is_space_before(beg) && !self.is_one_of(beg - 1, b"({[") {
            let mark = self.mark_before(&mut left, beg - 1);
            if !mark.is_some_and(|mark| matches!(mark.state, State::Starts(_))) {
                return;
            }
        }
        let host = Segment {
            is_backwards: false,
            divider: Some(b'.'),
            joiners: b"-_",
        };
        let least = if sign == Sign::Url { 1 } else { 2 };
        match self.address_segment(end, line.end, &host, &mut right) {
            Some((stop, pieces)) if pieces >= least => end = stop,
            _ => return,
        }
        let is_digit = |off: usize| self.text[off].is_ascii_digit();
        if sign != Sign::Mail {
            if end + 1 < line.end && self.text[end] == b':' && is_digit(end + 1) {
                end += 2;
                while end < line.end && is_digit(end) {
                    end += 1;
                }
            }
            // A password would follow here, which is not read.
            if end + 1 < line.end && self.text[end] == b':' && !self.is_space(end + 1) {
                return;
            }
        }
        if end < self.searched {
            return;
        }
        if sign != Sign::Mail && end < line.end && self.is_one_of(end, b"/?#") {
            end = self.address_tail(end, line.end, &mut right);
        }
        while end > beg && self.is_one_of(end - 1, b".,;:!?") {
            end -= 1;
        }
        if end < line.end
            && !self.is_space(end)
            && !self.is_one_of(end, b")}].!?,;:")
            && !(sign != Sign::Mail && self.is_one_of(end, b":*_~'\"<"))
        {
            let mark = self.mark_after(&mut right, end);
            if !mark.is_some_and(|mark| matches!(mark.state, State::Ends(_))) {
                self.searched = end;
                return;
            }
        }
        (self.marks[index].beg, self.marks[index].end) = (beg, beg);
        let closer = &mut self.marks[index + 1];
        (closer.beg, closer.end, closer.sign) = (end, end, sign);
        self.join(index, index + 1);
    }

    /// Where the path of an address ends.
    fn address_tail(&self, beg: usize, line_end: usize, cursor: &mut usize) -> usize {
        let mut off = beg;
        let (mut opening, mut closing) = (0, 0);
        while off < line_end {
            let (code, size) = decode(self.text, off);
            if is_unicode_whitespace(code) || code == u32::from(b'<') || code < 0x20 || code == 0x7f
            {
                break;
            }
            if code >= 0x80 {
                off += size;
                continue;
            }
            if !self.is_alphanumeric(off) && self.mark_after(cursor, off).is_some() {
                break;
            }
            opening += usize::from(self.text[off] == b'(');
            closing += usize::from(self.text[off] == b')');
            off += 1;
        }
        while off > beg {
            if self.text[off - 1] == b')' && closing > opening {
                closing -= 1;
            } else if !self.is_one_of(off - 1, b"?!.,:;*_~'\"") {
                break;
            }
            off -= 1;
        }
        off
    }

    fn next_resolved(&self, mut index: usize, off: usize) -> usize {
        while !self.marks[index].is_resolved() || self.marks[index].beg < off {
            index += 1;
        }
        index
    }

    fn write_marks(&self, lines: &[Line], builder: &mut Builder) {
        let mut line = 0;
        let mut off = lines[0].beg;
        let end = lines[lines.len() - 1].end;
        let mut index = self.next_resolved(0, 0);
        let mut is_verbatim = false;
        let mut breaks_here = false;
        // The ends of addresses whose start was left out are left out too.
        let mut open_addresses = Vec::new();
        loop {
            let mark = self.marks[index];
            let stop = lines[line].end.min(mark.beg);
            if stop > off {
                if is_verbatim {
                    builder.verbatim(&self.text[off..stop]);
                } else {
                    builder.words(&self.text[off..stop]);
                }
                off = stop;
            }
            if off >= mark.beg {
                let starts = matches!(mark.state, State::Starts(_));
                match mark.sign {
                    Sign::End => return,
                    Sign::Escape if is_newline(self.text[mark.beg + 1]) => breaks_here = true,
                    Sign::Escape => builder.words(&self.text[mark.beg + 1..mark.end]),
                    // Paseo's reader leaves these out.
                    Sign::Entity | Sign::EntityEnd | Sign::Reserve => {}
                    Sign::Star | Sign::Underscore => {
                        write_emphasis(mark.end - off, starts, builder)
                    }
                    Sign::Code | Sign::Dollar => {
                        is_verbatim = starts;
                        let kind = match (mark.sign, mark.end - mark.beg) {
                            (Sign::Code, _) => Kind::InlineCode,
                            (_, 1) => Kind::InlineMath,
                            _ => Kind::DisplayMath,
                        };
                        enter_or_leave(starts, builder, || kind);
                    }
                    Sign::Tilde => enter_or_leave(starts, builder, || Kind::Strikethrough),
                    Sign::Pipe => enter_or_leave(starts, builder, || Kind::Spoiler),
                    Sign::Bracket | Sign::Image => builder.enter(self.link(&mark)),
                    Sign::BracketEnd => {
                        builder.leave();
                        while mark.end > lines[line].end {
                            line += 1;
                        }
                    }
                    Sign::Angle { .. } | Sign::Mail | Sign::Url | Sign::Www => match mark.state {
                        State::Starts(closer) => {
                            open_addresses.push(closer);
                            builder.enter(self.address(&mark, closer));
                        }
                        _ if open_addresses.contains(&index) => builder.leave(),
                        _ => {}
                    },
                }
                off = mark.end;
                index = self.next_resolved(index + 1, off);
            }
            if off < lines[line].end {
                continue;
            }
            if off >= end {
                return;
            }
            let skip_blanks = |off: usize| {
                off + self.text[off..]
                    .iter()
                    .take_while(|c| is_blank(**c))
                    .count()
            };
            if is_verbatim {
                let stop = skip_blanks(off);
                builder.verbatim(&self.text[off..stop]);
                off = stop;
                if off < self.marks[index].beg && self.text.get(off).is_some_and(|c| is_newline(*c))
                {
                    builder.verbatim(b" ");
                }
            } else {
                let mut is_hard = breaks_here || self.breaks == Breaks::Hard;
                if !is_hard {
                    off = skip_blanks(off);
                    is_hard = off >= lines[line].end + 2
                        && self.text[..off].ends_with(b"  ")
                        && self.text.get(off).is_some_and(|c| is_newline(*c));
                }
                builder.leaf(if is_hard {
                    Kind::HardBreak
                } else {
                    Kind::SoftBreak
                });
            }
            line += 1;
            off = off.max(lines[line].beg);
            breaks_here = false;
        }
    }

    fn link(&self, mark: &Mark) -> Kind {
        let destination = &self.destinations[mark.destination];
        let target = Target {
            url: unescape(&self.text[destination.beg..destination.end]),
            title: Some(unescape(&destination.title)).filter(|title| !title.is_empty()),
        };
        if mark.sign == Sign::Image {
            Kind::Image(target)
        } else {
            Kind::Link(target)
        }
    }

    fn address(&self, opener: &Mark, closer: usize) -> Kind {
        let address = string(&self.text[opener.end..self.marks[closer].beg]);
        let start = match opener.sign {
            Sign::Www => "http://",
            Sign::Mail | Sign::Angle { is_mail: true } => "mailto:",
            _ => "",
        };
        Kind::Link(Target {
            url: format!("{start}{address}"),
            title: None,
        })
    }
}

#[derive(Default)]
struct Pairs {
    first: Option<usize>,
    last: Option<usize>,
}

fn enter_or_leave(starts: bool, builder: &mut Builder, kind: impl FnOnce() -> Kind) {
    if starts {
        builder.enter(kind());
    } else {
        builder.leave();
    }
}

fn write_emphasis(size: usize, starts: bool, builder: &mut Builder) {
    if !starts {
        (0..size.div_ceil(2)).for_each(|_| builder.leave());
        return;
    }
    if size % 2 == 1 {
        builder.enter(Kind::Emphasis);
    }
    (0..size / 2).for_each(|_| builder.enter(Kind::Strong));
}

/// What is known about the backticks in a block, so that they are not searched again and again.
#[derive(Default)]
struct Ticks {
    /// For each length, where the last run of it starts.
    last: [usize; MAX_TICKS],
    has_read_all: bool,
}

impl Ticks {
    /// Finds the code that starts at `beg` with `size` backticks. Returns the marks around it.
    fn code(
        &mut self,
        text: &[u8],
        lines: &[Line],
        beg: usize,
        size: usize,
    ) -> Option<[(usize, usize); 2]> {
        let is = |off: usize, c: u8| text.get(off) == Some(&c);
        let mut line = 0;
        let mut open_end = beg + size;
        let has_space_after = open_end < lines[0].end && is(open_end, b' ');
        let has_break_after = open_end == lines[0].end;
        if size > MAX_TICKS
            || self.last[size - 1] >= lines[lines.len() - 1].end
            || self.has_read_all && self.last[size - 1] < open_end
        {
            return None;
        }
        let mut only_space = true;
        let mut close_beg = open_end;
        let mut close_end;
        loop {
            let line_end = lines[line].end;
            while close_beg < line_end && text[close_beg] != b'`' {
                only_space &= text[close_beg] == b' ';
                close_beg += 1;
            }
            close_end = close_beg;
            while close_end < line_end && text[close_end] == b'`' {
                close_end += 1;
            }
            let found = close_end - close_beg;
            if found == size {
                break;
            }
            if found > 0 {
                only_space = false;
                if found < MAX_TICKS {
                    self.last[found - 1] = self.last[found - 1].max(close_beg);
                }
            }
            if close_end < line_end {
                close_beg = close_end;
                continue;
            }
            line += 1;
            let Some(next) = lines.get(line) else {
                self.has_read_all = true;
                return None;
            };
            close_beg = next.beg;
        }
        let has_space_before = close_beg > lines[line].beg && is(close_beg - 1, b' ');
        let has_break_before = close_beg == lines[line].beg;
        // One space at each end belongs to the marks.
        if !only_space
            && (has_space_after || has_break_after)
            && (has_space_before || has_break_before)
        {
            open_end = if has_space_after {
                open_end + 1
            } else {
                lines[1].beg
            };
            if has_space_before {
                close_beg -= 1;
            } else {
                close_beg = lines[line - 1].end;
                close_beg += text[close_beg..]
                    .iter()
                    .take_while(|c| is_blank(**c))
                    .count();
            }
        }
        Some([(beg, open_end), (close_beg, close_end)])
    }
}

/// The end of the address in angle brackets that starts at `beg`, and whether it is one for mail.
fn autolink(text: &[u8], beg: usize, max_end: usize) -> Option<(usize, bool)> {
    let rest = &text[beg + 1..max_end];
    url_length(rest)
        .map(|length| (length, false))
        .or_else(|| mail_length(rest).map(|length| (length, true)))
        .map(|(length, is_mail)| (beg + 1 + length + 1, is_mail))
}

fn url_length(rest: &[u8]) -> Option<usize> {
    let is_scheme = |c: &&u8| c.is_ascii_alphanumeric() || matches!(c, b'+' | b'-' | b'.');
    let scheme = rest.iter().take_while(is_scheme).count();
    if !(2..=31).contains(&scheme)
        || !rest[0].is_ascii_alphanumeric()
        || rest.get(scheme) != Some(&b':')
    {
        return None;
    }
    let is_path = |c: &&u8| !is_whitespace(**c) && !is_control(**c) && !matches!(c, b'<' | b'>');
    let end = scheme + rest[scheme..].iter().take_while(is_path).count();
    (rest.get(end) == Some(&b'>')).then_some(end)
}

fn mail_length(rest: &[u8]) -> Option<usize> {
    let is_name = |c: &&u8| c.is_ascii_alphanumeric() || b".!#$%&'*+/=?^_`{|}~-".contains(c);
    let name = rest.iter().take_while(is_name).count();
    if name == 0 || rest.get(name) != Some(&b'@') {
        return None;
    }
    let is_host = |c: &&u8| c.is_ascii_alphanumeric() || matches!(c, b'-' | b'.');
    let end = name + 1 + rest[name + 1..].iter().take_while(is_host).count();
    let is_label = |label: &[u8]| {
        (1..=63).contains(&label.len()) && !label.starts_with(b"-") && !label.ends_with(b"-")
    };
    let is_host = rest[name + 1..end].split(|c| *c == b'.').all(is_label);
    (is_host && rest.get(end) == Some(&b'>')).then_some(end)
}
