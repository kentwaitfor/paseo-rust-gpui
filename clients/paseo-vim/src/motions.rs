//! Where the motions go.

use crate::dispatch::Moved;
use crate::editor::{Caret, Direction, Spot, Token};
use crate::keymap::{Motion, MotionArgs};
use crate::places::{Pos, Sel};
use crate::session::Session;
use crate::state::{Fault, LetterSearch, Mode, Outcome};
use crate::units::{FAR, Line, is_word};

/// Where a caret came to that went up or down.
#[derive(Debug, Clone, Copy)]
struct Beside {
    pos: Pos,
    /// It could not go further.
    hit_side: bool,
}

/// What a word is made of.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Sort {
    Letters,
    Signs,
    /// Everything but spaces.
    Any,
    Spaces,
}

impl Sort {
    fn has(self, line: &Line, ch: i64) -> bool {
        line.at(ch).is_some_and(|unit| {
            let is_space = crate::units::is_space(unit);
            match self {
                Self::Letters => is_word(unit),
                Self::Signs => !is_word(unit) && !is_space,
                Self::Any => !is_space,
                Self::Spaces => is_space,
            }
        })
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Word {
    from: i64,
    to: i64,
    line: i64,
}

/// How much of a word is meant.
#[derive(Debug, Clone, Copy, Default)]
pub struct WordKind {
    pub with_spaces: bool,
    pub inner: bool,
    pub big: bool,
    pub no_signs: bool,
    pub crosses_lines: bool,
}

impl Session<'_> {
    pub fn go(
        &mut self,
        motion: Motion,
        head: Pos,
        args: &mut MotionArgs,
        has_operator: bool,
    ) -> Outcome<Option<Moved>> {
        let repeat = args.repeat;
        let to = match motion {
            Motion::ToTopLine => self.to_text(self.visible_lines().0 + repeat - 1),
            Motion::ToMiddleLine => {
                let (top, bottom) = self.visible_lines();
                self.to_text((top + bottom).div_euclid(2))
            }
            Motion::ToBottomLine => self.to_text(self.visible_lines().1 - repeat + 1),
            Motion::ByLetters => head.beside(if args.forward { repeat } else { -repeat }),
            Motion::ByLines => self.by_lines(head, args),
            Motion::ByRows => self.by_rows(head, repeat, args.forward),
            Motion::ByWords => {
                let to = self.to_word(head, repeat, args);
                return Ok(to.map(Moved::To));
            }
            Motion::ByParagraph => self.to_paragraph(head, repeat, args.forward),
            Motion::BySentence => self.to_sentence(head, repeat, args.forward),
            Motion::ByPage => {
                let height = self.editor.page().whole_height;
                self.beside(head, repeat, args.forward, Some(height), None)
                    .pos
            }
            Motion::ByHalfPage => self.by_half_page(head, args),
            Motion::ToLineOrEdge => {
                let edge = if args.forward { self.last_line() } else { 0 };
                self.to_text(if args.repeat_is_explicit {
                    repeat - 1
                } else {
                    edge
                })
            }
            Motion::ToRowEnd => {
                self.run(|editor| editor.go_to_row_edge(Direction::Ahead));
                self.head()
            }
            Motion::ToRowStart => {
                self.run(|editor| editor.go_to_row_edge(Direction::Back));
                self.head()
            }
            Motion::ToLineStart => Pos::new(head.line, 0),
            Motion::ToFirstLetter => self.to_text(head.line),
            Motion::ToLineEnd => self.line_end_below(head, repeat, true),
            Motion::ToMatchingBracket => return Ok(self.to_matching_bracket(head).map(Moved::To)),
            Motion::ToLetter => {
                self.shared.letter_search = LetterSearch {
                    offset: 0,
                    forward: args.forward,
                    letter: args.letter,
                };
                self.to_letter(repeat, args.forward, args.letter, head)
                    .unwrap_or(head)
            }
            Motion::TillLetter => {
                let offset = if args.forward { -1 } else { 1 };
                self.shared.letter_search = LetterSearch {
                    offset,
                    forward: args.forward,
                    letter: args.letter,
                };
                let to = self.to_letter(repeat, args.forward, args.letter, head);
                return Ok(to.map(|to| Moved::To(to.beside(offset))));
            }
            Motion::RepeatLetterSearch => self.repeat_letter_search(head, args),
            Motion::ToMark => {
                let mark = args.letter.and_then(|name| self.mark_pos(name));
                let to = mark.map(|mark| {
                    if args.linewise {
                        self.to_text(mark.line)
                    } else {
                        mark
                    }
                });
                return Ok(to.map(Moved::To));
            }
            Motion::JumpToMark => self.jump_to_mark(head, args)?,
            Motion::ToSymbol => {
                let to = args
                    .letter
                    .map(|letter| self.to_symbol(repeat, args.forward, letter));
                to.unwrap_or(head)
            }
            Motion::ToColumn => {
                self.vim.state.wanted_ch = repeat - 1;
                self.vim.state.wanted_left = self.spot(head).left;
                self.clip(Pos::new(self.head().line, repeat - 1), None)
            }
            Motion::ToOtherEnd => {
                let Sel { anchor, head } = self.vim.state.sel;
                return Ok(Some(if self.vim.state.is_block && args.same_line {
                    Moved::Range(
                        self.clip(Pos::new(anchor.line, head.ch), None),
                        self.clip(Pos::new(head.line, anchor.ch), None),
                    )
                } else {
                    Moved::Range(head, anchor)
                }));
            }
            Motion::ToMatch => return Ok(self.go_to_match(args)?.map(Moved::To)),
            Motion::SelectMatch => return self.select_match(args, has_operator),
            Motion::TextObject => return self.text_object(head, args),
            Motion::OverLines => Pos::new(head.line + repeat - 1, FAR),
        };
        Ok(Some(Moved::To(to)))
    }

    /// The start of the text in a line.
    pub fn to_text(&self, line: i64) -> Pos {
        Pos::new(line, self.text_start(line))
    }

    /// The first and the last line that are in sight.
    fn visible_lines(&self) -> (i64, i64) {
        let page = self.editor.page();
        let line = |y| self.pos(self.editor.place_at(0.0, y).unwrap_or(0)).line;
        (line(page.top + 6.0), line(page.top + page.height - 10.0))
    }

    /// Where a letter is. If it is too far from what is in sight, the original takes the corner of the window.
    pub fn spot(&self, pos: Pos) -> Spot {
        self.editor.spot(self.index(pos)).unwrap_or_else(|| {
            let (left, top) = self.editor.page().corner;
            Spot {
                left: -left,
                top: -top,
                bottom: -top,
            }
        })
    }

    fn beside(
        &self,
        from: Pos,
        times: i64,
        forward: bool,
        distance: Option<f64>,
        wanted: Option<f64>,
    ) -> Beside {
        let mut caret = Caret {
            place: self.index(from),
            ends_row: false,
            wanted,
        };
        for _ in 0..times {
            let before = caret;
            caret = self
                .editor
                .beside(caret, Direction::ahead_if(forward), distance);
            if caret == before {
                break;
            }
        }
        let pos = self.pos(caret.place);
        let hit_side = if forward {
            caret.place == self.editor.text().len()
                && wanted.is_none_or(|wanted| pos.ch as f64 != wanted)
                && from.line == pos.line
        } else {
            caret.place == 0 && wanted != Some(0.0) && from.line == 0 && from.ch != 0
        };
        Beside {
            pos,
            hit_side: hit_side && times != 0,
        }
    }

    fn by_lines(&mut self, head: Pos, args: &MotionArgs) -> Pos {
        let mut ch = head.ch;
        match self.vim.state.last_motion {
            Some(
                Motion::ByLines
                | Motion::ByRows
                | Motion::ByHalfPage
                | Motion::ToColumn
                | Motion::ToLineEnd,
            ) => ch = self.vim.state.wanted_ch,
            _ => self.vim.state.wanted_ch = ch,
        }
        let repeat = args.repeat + args.repeat_offset;
        let line = head.line + if args.forward { repeat } else { -repeat };
        let last = self.last_line();
        if line < 0 && head.line == 0 {
            return Pos::new(head.line, 0);
        }
        if line > last && head.line == last {
            return self.line_end_below(head, args.repeat, false);
        }
        if args.to_first_letter {
            ch = self.text_start(line);
            self.vim.state.wanted_ch = ch;
        }
        let to = Pos::new(line, ch);
        self.vim.state.wanted_left = self.spot(to).left;
        to
    }

    fn by_rows(&mut self, head: Pos, repeat: i64, forward: bool) -> Pos {
        if !matches!(
            self.vim.state.last_motion,
            Some(
                Motion::ByLines
                    | Motion::ByRows
                    | Motion::ByHalfPage
                    | Motion::ToColumn
                    | Motion::ToLineEnd
            )
        ) {
            self.vim.state.wanted_left = self.spot(head).left;
        }
        let left = self.vim.state.wanted_left;
        let Beside { mut pos, hit_side } = self.beside(head, repeat, forward, None, Some(left));
        if hit_side {
            let top = if forward {
                self.spot(pos).top + 8.0
            } else {
                self.spot(Pos::new(0, 0)).top
            };
            pos = self.pos(self.editor.place_at(left, top).unwrap_or(0));
        }
        self.vim.state.wanted_ch = pos.ch;
        pos
    }

    fn by_half_page(&mut self, head: Pos, args: &MotionArgs) -> Pos {
        let page = self.editor.page();
        let repeat = if args.repeat == 0 {
            (page.height / (2.0 * page.line_height) + 0.5).floor() as i64
        } else {
            args.repeat
        };
        let before = self.spot(head).top;
        let to = self.by_rows(head, repeat, args.forward);
        let after = self.spot(to).top;
        self.editor.scroll_to(None, Some(page.top + after - before));
        to
    }

    fn line_end_below(&mut self, head: Pos, repeat: i64, is_wanted: bool) -> Pos {
        let to = Pos::new(head.line + repeat - 1, FAR);
        if is_wanted {
            let end = self.within(to).beside(-1);
            self.vim.state.wanted_ch = FAR;
            self.vim.state.wanted_left = self.spot(end).left;
        }
        to
    }

    fn to_matching_bracket(&self, head: Pos) -> Option<Pos> {
        let line = self.line(head.line);
        for ch in head.ch..line.len() {
            let is_bracket = "()[]{}".chars().any(|bracket| line.is(ch, bracket));
            if !is_bracket {
                continue;
            }
            let at = self.index(Pos::new(head.line, ch));
            if self.editor.token(at + 1) != Token::Other {
                continue;
            }
            let before = self.editor.matching_bracket(at + 1, Direction::Back);
            let other = before.or_else(|| self.editor.matching_bracket(at, Direction::Ahead));
            return other.map(|other| self.pos(other.start));
        }
        Some(head)
    }

    fn to_letter(
        &self,
        repeat: i64,
        forward: bool,
        letter: Option<char>,
        from: Pos,
    ) -> Option<Pos> {
        let letter = letter?;
        let line = self.line(from.line);
        let mut ch = from.ch;
        for _ in 0..repeat {
            ch = if forward {
                (ch + 1..line.len()).find(|ch| line.is(*ch, letter))?
            } else {
                // The original looks at the first letter also if it is there already.
                (0..=(ch - 1).max(0))
                    .rev()
                    .find(|ch| line.is(*ch, letter))?
            };
        }
        (repeat > 0).then(|| Pos::new(self.head().line, ch))
    }

    fn repeat_letter_search(&mut self, head: Pos, args: &mut MotionArgs) -> Pos {
        let last = self.shared.letter_search;
        let forward = args.forward == last.forward;
        let step = if forward { -1 } else { 1 };
        let offset = if last.offset == 0 { 0 } else { step };
        self.set_caret(self.head().beside(-offset));
        args.inclusive = forward;
        match self.to_letter(args.repeat, forward, last.letter, self.head()) {
            Some(to) => to.beside(offset),
            None => {
                self.set_caret(self.head().beside(offset));
                head
            }
        }
    }

    fn jump_to_mark(&self, head: Pos, args: &MotionArgs) -> Outcome<Pos> {
        let mut best = head;
        for _ in 0..args.repeat {
            let caret = best;
            for (name, mark) in self.vim.state.marks.iter() {
                if !name.is_ascii_lowercase() {
                    continue;
                }
                let Some(mark) = mark.find() else {
                    let error = "TypeError: Cannot read properties of null (reading 'line')";
                    return Err(Fault(error.to_owned()));
                };
                let is_behind = if args.forward {
                    mark < caret
                } else {
                    caret < mark
                };
                if is_behind || args.linewise && mark.line == caret.line {
                    continue;
                }
                let is_between = if args.forward {
                    caret < mark && mark < best
                } else {
                    best < mark && mark < caret
                };
                if caret == best || is_between {
                    best = mark;
                }
            }
            if best == caret {
                break;
            }
        }
        Ok(if args.linewise {
            self.to_text(best.line)
        } else {
            best
        })
    }

    // Matches of the last search.

    fn is_going_back(&self, forward: bool) -> bool {
        forward == self.shared.is_reversed
    }

    fn go_to_match(&mut self, args: &MotionArgs) -> Outcome<Option<Pos>> {
        self.vim.state.has_searched = true;
        let Some(query) = self.shared.query.clone() else {
            return Ok(None);
        };
        self.highlight_soon(&query);
        let to = self.find_next(self.is_going_back(args.forward), &query, args.repeat)?;
        if to.is_none() {
            let hint = if self.shared.reads_javascript() {
                " (set nopcre to use Vim regexps)"
            } else {
                ""
            };
            self.notify(format!("No match found {query}{hint}"));
        }
        Ok(to)
    }

    fn select_match(&mut self, args: &MotionArgs, has_operator: bool) -> Outcome<Option<Moved>> {
        self.vim.state.has_searched = true;
        let Some(query) = self.shared.query.clone() else {
            return Ok(None);
        };
        let goes_back = self.is_going_back(args.forward);
        let Some((from, to)) = self.find_next_or_here(goes_back, &query, args.repeat)? else {
            return Ok(None);
        };
        if has_operator {
            return Ok(Some(Moved::Range(from, to)));
        }
        let to = to.beside(-1);
        let state = &mut self.vim.state;
        if state.is_visual {
            if state.is_line || state.is_block {
                state.is_line = false;
                state.is_block = false;
                self.set_mode(Mode::Visual);
            }
            let end = if self.shared.is_reversed == args.forward {
                from
            } else {
                to
            };
            return Ok(Some(Moved::Range(self.vim.state.sel.anchor, end)));
        }
        state.is_visual = true;
        state.is_line = false;
        state.is_block = false;
        self.set_mode(Mode::Visual);
        Ok(Some(if goes_back {
            Moved::Range(to, from)
        } else {
            Moved::Range(from, to)
        }))
    }

    // Words.

    /// The caret, or the letter that is selected alone.
    fn caret_letter(&self) -> Pos {
        if crate::units::count(&self.selected_text()) == 1 {
            self.head().min(self.anchor())
        } else {
            self.head()
        }
    }

    /// The word at a place, or else the next one in the line.
    pub fn word_at(&self, kind: WordKind, at: Option<Pos>) -> Option<(Pos, Pos)> {
        let caret = at.unwrap_or_else(|| self.caret_letter());
        let line = self.line(caret.line);
        let mut end_line = line.clone();
        let mut end_number = caret.line;
        let mut ch = caret.ch;
        let mut next_word = None;
        let mut sort = if kind.no_signs {
            Sort::Letters
        } else {
            Sort::Any
        };
        if kind.inner && line.is_space_at(ch) {
            sort = Sort::Spaces;
        } else {
            while !sort.has(&line, ch) {
                ch += 1;
                if ch >= line.len() {
                    if !kind.crosses_lines {
                        return None;
                    }
                    ch -= 1;
                    next_word = self.find_word(caret, true, kind.big, true);
                    break;
                }
            }
            sort = if kind.big {
                Sort::Any
            } else if Sort::Letters.has(&line, ch) {
                Sort::Letters
            } else {
                Sort::Signs
            };
        }
        let (mut start, mut end) = (ch, ch);
        while sort.has(&line, start) {
            start -= 1;
        }
        start += 1;
        if let Some(word) = next_word {
            end = word.to;
            end_number = word.line;
            end_line = self.line(end_number);
            if end_line.is_empty() && end == 0 {
                end += 1;
            }
        } else {
            while sort.has(&line, end) {
                end += 1;
            }
        }
        if kind.with_spaces {
            let word_end = end;
            let starts_with_space = caret.ch <= start && line.is_space_at(caret.ch);
            if !starts_with_space {
                while end_line.is_space_at(end) {
                    end += 1;
                }
            }
            if word_end == end || starts_with_space {
                let word_start = start;
                while start > 0 && line.is_space_at(start - 1) {
                    start -= 1;
                }
                if start == 0 && !starts_with_space {
                    start = word_start;
                }
            }
        }
        Some((Pos::new(caret.line, start), Pos::new(end_number, end)))
    }

    fn find_word(&self, from: Pos, forward: bool, big: bool, takes_empty: bool) -> Option<Word> {
        let step = if forward { 1 } else { -1 };
        let sorts: &[Sort] = if big {
            &[Sort::Any]
        } else {
            &[Sort::Letters, Sort::Signs]
        };
        let mut number = from.line;
        let mut ch = from.ch;
        let mut line = self.line(number);
        if takes_empty && line.is_empty() {
            number += step;
            if !self.is_line(number) {
                return None;
            }
            line = self.line(number);
            ch = if forward { 0 } else { line.len() };
        }
        loop {
            if takes_empty && line.is_empty() {
                return Some(Word {
                    from: 0,
                    to: 0,
                    line: number,
                });
            }
            let is_inside = |ch: i64| if forward { ch < line.len() } else { ch > -1 };
            while is_inside(ch) {
                let Some(sort) = sorts.iter().find(|sort| sort.has(&line, ch)) else {
                    ch += step;
                    continue;
                };
                let start = ch;
                while is_inside(ch) && sort.has(&line, ch) {
                    ch += step;
                }
                // At the end of a word the next one is meant.
                if Pos::new(number, start) == from && ch == start + step {
                    continue;
                }
                return Some(Word {
                    from: start.min(ch + 1),
                    to: start.max(ch),
                    line: number,
                });
            }
            number += step;
            if !self.is_line(number) {
                return None;
            }
            line = self.line(number);
            ch = if forward { 0 } else { line.len() };
        }
    }

    fn to_word(&self, from: Pos, repeat: i64, args: &MotionArgs) -> Option<Pos> {
        let MotionArgs {
            forward,
            word_end,
            big_word,
            ..
        } = *args;
        let passes_start = forward != word_end;
        let repeat = repeat + i64::from(passes_start);
        let mut words = Vec::new();
        let mut at = from;
        for _ in 0..repeat {
            let word = self.find_word(at, forward, big_word, !(forward && word_end));
            let Some(word) = word else {
                let last = self.last_line();
                let end = self.line_len(last);
                words.push(if forward {
                    Word {
                        from: end,
                        to: end,
                        line: last,
                    }
                } else {
                    Word {
                        from: 0,
                        to: 0,
                        line: 0,
                    }
                });
                break;
            };
            words.push(word);
            at = Pos::new(word.line, if forward { word.to - 1 } else { word.from });
        }
        let is_cut_short = words.len() as i64 != repeat;
        let first = *words.first()?;
        let mut last = words.pop()?;
        if passes_start && !is_cut_short {
            let edge = if forward { first.from } else { first.to };
            if Pos::new(first.line, edge) != from {
                last = words.pop()?;
            }
        }
        let ch = match (forward, word_end) {
            (true, true) => last.to - 1,
            (false, true) => last.to,
            (_, false) => last.from,
        };
        Some(Pos::new(last.line, ch))
    }
}
