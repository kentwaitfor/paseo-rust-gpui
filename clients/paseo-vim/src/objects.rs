//! Paragraphs, sentences, brackets, quotes and the other things that a command can take as a whole.

use crate::dispatch::Moved;
use crate::editor::Token;
use crate::keymap::MotionArgs;
use crate::motions::WordKind;
use crate::places::{Pos, Sel};
use crate::session::Session;
use crate::state::{Fault, Outcome};
use crate::units::{Line, is_latin};

/// Brackets further away are not looked for.
const MOST_LINES: i64 = 1000;
const LONGEST_LINE: i64 = 10000;

fn ends_sentence(line: &Line, ch: i64) -> bool {
    ".?!".chars().any(|sign| line.is(ch, sign))
}

/// What a bracket belongs with, and which of the two opens.
fn pair(bracket: char) -> Option<(char, char)> {
    ["()", "[]", "{}", "<>"].iter().find_map(|pair| {
        let open = pair.chars().next()?;
        let close = pair.chars().next_back()?;
        pair.contains(bracket).then_some((open, close))
    })
}

impl Session<'_> {
    pub fn text_object(&mut self, head: Pos, args: &mut MotionArgs) -> Outcome<Option<Moved>> {
        let name = match args.letter {
            Some('b') => '(',
            Some('B') => '{',
            other => other.unwrap_or_default(),
        };
        let with_edges = !args.inner;
        let mut starts_there = false;
        let found = match name {
            '(' | ')' | '[' | ']' | '{' | '}' | '<' | '>' => {
                starts_there = true;
                match self.within_brackets(head, name, with_edges) {
                    Some(found) => Some(found),
                    None => {
                        if matches!(name, '<' | '>') {
                            return Err(Fault(format!(
                                "SyntaxError: Invalid regular expression: /\\{name}/gmu: Invalid escape"
                            )));
                        }
                        let from = self.index(head);
                        let next = self.editor.text()[from..].find(name).map(|at| from + at);
                        next.and_then(|at| self.within_brackets(self.pos(at), name, with_edges))
                    }
                }
            }
            '\'' | '"' | '`' => {
                starts_there = true;
                Some(self.within_quotes(head, name, with_edges))
            }
            'W' | 'w' => self.words(args.repeat.max(1), name == 'W', with_edges),
            'p' => {
                let (start, mut end) = self.paragraph(head, args.repeat, with_edges);
                args.linewise = true;
                if self.vim.state.is_visual {
                    self.vim.state.is_line = true;
                } else {
                    end.line -= 1;
                }
                Some((start, end))
            }
            't' => {
                let mut at = self.index(head);
                if self.editor.text()[at..].starts_with('<') {
                    at += 1;
                }
                Some(self.editor.tags(at).map_or((head, head), |tags| {
                    let (start, end) = if with_edges {
                        (tags.open.start, tags.close.end)
                    } else {
                        (tags.open.end, tags.close.start)
                    };
                    (self.pos(start), self.pos(end))
                }))
            }
            's' => {
                let mut head = head;
                if head.ch > 0 && ends_sentence(&self.line(head.line), head.ch) {
                    head.ch -= 1;
                }
                let end = self.sentence_end(head, args.repeat, with_edges);
                let mut start = self.sentence_start(head, args.repeat, with_edges);
                if self.line(start.line).is_space_at(start.ch)
                    && self.line(end.line).is_space_at(end.ch - 1)
                {
                    start.ch += 1;
                }
                Some((start, end))
            }
            _ => None,
        };
        Ok(found.map(|(start, end)| {
            if self.vim.state.is_visual {
                self.grown(start, end, starts_there)
            } else {
                Moved::Range(start, end)
            }
        }))
    }

    /// Makes what is selected larger, so that all of this is in it.
    fn grown(&self, start: Pos, end: Pos, starts_there: bool) -> Moved {
        let Sel {
            mut anchor,
            mut head,
        } = self.vim.state.sel;
        if starts_there {
            (anchor, head) = (start, start);
        }
        let (start, end) = (start.min(end), start.max(end));
        if head < anchor {
            head = head.min(start);
            anchor = anchor.max(end);
        } else {
            anchor = anchor.min(start);
            head = head.max(end).beside(-1);
            if head.ch == -1 && head.line != 0 {
                head = Pos::new(head.line - 1, self.line_len(head.line - 1));
            }
        }
        Moved::Range(anchor, head)
    }

    fn words(&self, repeat: i64, big: bool, with_spaces: bool) -> Option<(Pos, Pos)> {
        let kind = WordKind {
            with_spaces,
            inner: !with_spaces,
            big,
            no_signs: big,
            crosses_lines: true,
        };
        let mut found: Option<(Pos, Pos)> = None;
        for _ in 0..repeat {
            let Some((start, end)) = self.word_at(kind, found.map(|(_, end)| end)) else {
                break;
            };
            let first = found.map_or(start, |(first, _)| first);
            if found == Some((first, end)) {
                break;
            }
            found = Some((first, end));
        }
        found
    }

    fn within_brackets(&self, from: Pos, bracket: char, with_edges: bool) -> Option<(Pos, Pos)> {
        let (open, close) = pair(bracket)?;
        let from = from.beside(i64::from(self.line(from.line).is(from.ch, open)));
        let start = self.scan_brackets(from, false, open, close)?;
        let end = self.scan_brackets(from, true, open, close)?;
        let (mut start, mut end) = (start.min(end), start.max(end));
        if with_edges {
            end.ch += 1;
        } else {
            start.ch += 1;
        }
        Some((start, end))
    }

    /// The next bracket that is not closed on the way.
    fn scan_brackets(&self, from: Pos, forward: bool, open: char, close: char) -> Option<Pos> {
        let step = if forward { 1 } else { -1 };
        let mut depth = 0;
        for offset in 0..MOST_LINES {
            let number = from.line + offset * step;
            if !self.is_line(number) {
                return None;
            }
            let line = self.line(number);
            if line.len() > LONGEST_LINE {
                continue;
            }
            let mut ch = match (offset == 0, forward) {
                (true, true) => from.ch,
                (true, false) => from.ch - 1,
                (false, true) => 0,
                (false, false) => line.len() - 1,
            };
            while (0..line.len()).contains(&ch) {
                let goes_in = line.is(ch, if forward { open } else { close });
                if goes_in {
                    depth += 1;
                } else if line.is(ch, if forward { close } else { open }) {
                    if depth == 0 {
                        return Some(Pos::new(number, ch));
                    }
                    depth -= 1;
                }
                ch += step;
            }
        }
        None
    }

    fn within_quotes(&self, head: Pos, quote: char, with_edges: bool) -> (Pos, Pos) {
        let line = self.line(head.line);
        let is_quote = |ch: &i64| line.is(*ch, quote);
        let mut at = head;
        let mut end = 0;
        let first = (0..line.len()).find(is_quote).unwrap_or(-1);
        if at.ch < first {
            at.ch = first;
        } else if first < at.ch && is_quote(&at.ch) {
            let is_text = |pos| self.editor.token(self.index(pos)) == Token::Text;
            let opens = is_text(head.beside(1)) && !is_text(head);
            if !opens {
                end = at.ch;
                at.ch -= 1;
            }
        }
        // Zero is nothing found, also where it was found there.
        let mut start = if is_quote(&at.ch) && end == 0 {
            at.ch + 1
        } else {
            (0..=at.ch).rev().find(is_quote).map_or(0, |ch| ch + 1)
        };
        if start != 0 && end == 0 {
            end = (start..line.len()).find(is_quote).unwrap_or(0);
        }
        if start == 0 || end == 0 {
            return (at, at);
        }
        if with_edges {
            start -= 1;
            end += 1;
        }
        (Pos::new(at.line, start), Pos::new(at.line, end))
    }

    // Paragraphs.

    pub fn to_paragraph(&self, head: Pos, mut repeat: i64, forward: bool) -> Pos {
        let step = if forward { 1 } else { -1 };
        let mut line = head.line;
        while self.is_line(line) && repeat > 0 {
            if !self.is_empty_line(line) && self.is_empty_line(line + step) {
                repeat -= 1;
            }
            line += step;
        }
        Pos::new(line, 0)
    }

    fn paragraph(&self, head: Pos, mut repeat: i64, with_space: bool) -> (Pos, Pos) {
        let changes = |line, step| self.is_empty_line(line) != self.is_empty_line(line + step);
        let mut first = head.line;
        if self.vim.state.is_line && changes(first, 1) {
            let anchor = self.vim.state.sel.anchor.line;
            if changes(anchor, -1) && (!with_space || anchor != first) {
                first += 1;
            }
        }
        let mut starts_empty = self.is_empty_line(first);
        let mut line = first;
        while line <= self.last_line() && repeat != 0 {
            if changes(line, 1) && (!with_space || self.is_empty_line(line) != starts_empty) {
                repeat -= 1;
            }
            line += 1;
        }
        let end = Pos::new(line, 0);
        // The last one takes the empty lines before it.
        let takes_before = with_space && line > self.last_line() && !starts_empty;
        if takes_before {
            starts_empty = true;
        }
        line = first;
        while line > 0 {
            let is_open = takes_before && self.is_empty_line(line) != starts_empty && line != first;
            if !is_open && changes(line, -1) {
                break;
            }
            line -= 1;
        }
        (Pos::new(line, 0), end)
    }

    // Sentences.

    pub fn to_sentence(&self, head: Pos, repeat: i64, forward: bool) -> Pos {
        let mut at = head;
        for _ in 0..repeat {
            let next = if forward {
                self.next_sentence(at)
            } else {
                self.sentence_before(at)
            };
            if next == at {
                break;
            }
            at = next;
        }
        at
    }

    /// The next letter, or an empty line.
    fn next_letter(&self, at: Pos, line: &mut Line, forward: bool) -> Option<Pos> {
        let step = if forward { 1 } else { -1 };
        if (0..line.len()).contains(&(at.ch + step)) {
            return Some(at.beside(step));
        }
        let number = at.line + step;
        if !self.is_line(number) {
            return None;
        }
        *line = self.line(number);
        Some(Pos::new(number, if forward { 0 } else { line.len() - 1 }))
    }

    fn next_sentence(&self, from: Pos) -> Pos {
        let mut line = self.line(from.line);
        let starts_empty = line.is_empty();
        let mut stops = starts_empty;
        let mut last = from;
        let mut at = from;
        while let Some(next) = self.next_letter(at, &mut line, true) {
            at = next;
            last = at;
            let is_empty = line.is_empty();
            if is_empty && !starts_empty || stops && !is_empty && !line.is_space_at(at.ch) {
                return at;
            }
            if ends_sentence(&line, at.ch)
                && !stops
                && (at.ch == line.len() - 1 || line.is_space_at(at.ch + 1))
            {
                stops = true;
            }
        }
        let line = self.line(last.line);
        let end = (0..line.len()).rev().find(|ch| !line.is_space_at(*ch));
        Pos::new(last.line, end.unwrap_or(0))
    }

    fn sentence_before(&self, from: Pos) -> Pos {
        let mut line = self.line(from.line);
        let mut skips_empty = line.is_empty();
        let mut last: Option<Pos> = None;
        let mut at = from;
        while let Some(next) = self.next_letter(at, &mut line, false) {
            at = next;
            if line.is_empty() && !skips_empty {
                return last.unwrap_or(at);
            }
            if ends_sentence(&line, at.ch)
                && let Some(last) = last.filter(|last| *last != at.beside(1))
            {
                return last;
            }
            if !line.is_empty() && !line.is_space_at(at.ch) {
                skips_empty = false;
                last = Some(at);
            }
        }
        let number = last.map_or(from.line, |last| last.line);
        let line = self.line(number);
        let start = (0..line.len()).find(|ch| !line.is_space_at(*ch));
        Pos::new(number, start.unwrap_or(0))
    }

    fn sentence_end(&self, from: Pos, repeat: i64, with_space: bool) -> Pos {
        let line = self.line(from.line);
        let mut end = from.ch;
        for _ in 0..repeat {
            if line.is_empty() {
                break;
            }
            // Behind the end it still counts one more.
            let sign = (end + 1..line.len()).find(|ch| ends_sentence(&line, *ch));
            end = match sign {
                Some(mut sign) => {
                    while with_space && line.is_space_at(sign + 1) {
                        sign += 1;
                    }
                    sign + 1
                }
                None => (line.len() - 1).max(end) + 1,
            };
        }
        Pos::new(from.line, end)
    }

    fn sentence_start(&self, from: Pos, repeat: i64, with_space: bool) -> Pos {
        let line = self.line(from.line);
        let mut at = from.ch;
        for _ in 0..repeat {
            if line.is_empty() {
                break;
            }
            let next = sentence_start_in(&line, at, with_space);
            if next == at {
                break;
            }
            at = next;
        }
        Pos::new(from.line, at)
    }

    // Symbols after `[` and `]`.

    pub fn to_symbol(&self, repeat: i64, forward: bool, symbol: char) -> Pos {
        let mut found = self.head();
        let Some(mut hunt) = Hunt::new(symbol, forward) else {
            return found;
        };
        let step = if forward { 1 } else { -1 };
        let end = if forward { self.last_line() + 1 } else { -1 };
        let mut number = found.line;
        let mut line = self.line(number);
        let mut ch = if hunt.kind == HuntKind::Directive {
            0
        } else {
            found.ch
        };
        let mut left = repeat;
        while number != end && left != 0 {
            ch += step;
            if line.at(ch).is_none() {
                number += step;
                line = self.line(number);
                ch = if forward { 0 } else { (line.len() - 1).max(0) };
            }
            if hunt.is_there(&line, ch) {
                found = Pos::new(number, ch);
                left -= 1;
            }
        }
        // The place where it stopped, unless there is nothing.
        if line.at(ch).is_some() || hunt.kind == HuntKind::Section {
            Pos::new(number, ch)
        } else {
            found
        }
    }
}

fn sentence_start_in(line: &Line, from: i64, with_space: bool) -> i64 {
    let mut last = from;
    // Behind the last letter there is no letter before either.
    let mut ch = if (0..line.len()).contains(&(from - 1)) {
        from - 1
    } else {
        -1
    };
    while ch >= 0 {
        if ends_sentence(line, ch) {
            return if with_space && line.is_space_at(ch + 1) {
                ch + 1
            } else {
                last
            };
        }
        if !line.is_space_at(ch) {
            last = ch;
        }
        ch -= 1;
    }
    let stopped = if (0..line.len()).contains(&(from - 1)) {
        0
    } else {
        from
    };
    if with_space && line.is_space_at(stopped) {
        stopped
    } else {
        last
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum HuntKind {
    Bracket,
    Section,
    Comment,
    Method,
    /// A line such as `#if`.
    Directive,
}

struct Hunt {
    kind: HuntKind,
    forward: bool,
    symbol: char,
    other: Option<char>,
    depth: i64,
    last: Option<char>,
}

impl Hunt {
    fn new(symbol: char, forward: bool) -> Option<Self> {
        let kind = match symbol {
            '(' | ')' | '{' | '}' => HuntKind::Bracket,
            '[' | ']' => HuntKind::Section,
            '*' | '/' => HuntKind::Comment,
            'm' | 'M' => HuntKind::Method,
            '#' => HuntKind::Directive,
            _ => return None,
        };
        let other = match (forward, symbol) {
            (true, ')') => Some('('),
            (true, '}') => Some('{'),
            (false, '(') => Some(')'),
            (false, '{') => Some('}'),
            _ => None,
        };
        let is_same = symbol == if forward { ']' } else { '[' };
        let symbol = match kind {
            HuntKind::Section if is_same => '{',
            HuntKind::Section => '}',
            HuntKind::Method if symbol == 'm' => '{',
            HuntKind::Method => '}',
            _ => symbol,
        };
        Some(Self {
            kind,
            forward,
            symbol,
            other,
            depth: 0,
            last: None,
        })
    }

    fn is_there(&mut self, line: &Line, ch: i64) -> bool {
        let letter = line.at(ch).and_then(crate::units::char_of);
        match self.kind {
            HuntKind::Bracket => {
                if letter == Some(self.symbol) {
                    self.depth += 1;
                    return self.depth >= 1;
                }
                if letter.is_some() && letter == self.other {
                    self.depth -= 1;
                }
                false
            }
            HuntKind::Section => ch == 0 && letter == Some(self.symbol),
            HuntKind::Comment => {
                let is_end = self.last == Some('*') && letter == Some('/');
                self.last = letter;
                is_end
            }
            HuntKind::Method => letter == Some(self.symbol),
            HuntKind::Directive => letter == Some('#') && self.is_directive(line),
        }
    }

    fn is_directive(&mut self, line: &Line) -> bool {
        let text = line.slice(0, line.len());
        let name = text.strip_prefix('#').unwrap_or_default();
        let name = &name[..name.find(|letter| !is_latin(letter)).unwrap_or(name.len())];
        match name {
            "endif" => {
                if self.forward && self.depth == 0 {
                    return true;
                }
                self.depth += 1;
            }
            "if" => {
                if !self.forward && self.depth == 0 {
                    return true;
                }
                self.depth -= 1;
            }
            _ => {}
        }
        name == "else" && self.depth == 0
    }
}
