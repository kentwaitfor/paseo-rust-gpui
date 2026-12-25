//! What the operators do with a part of the text.

use crate::actions::InsertMode;
use crate::editor::{Direction, Indenting};
use crate::keymap::{Motion, Operator, OperatorArgs};
use crate::places::{Pos, Sel};
use crate::registers::Taken;
use crate::session::Session;
use crate::state::Outcome;
use crate::units::{self, FAR, Line, is_blank, is_space, is_space_char, is_upper};

/// The letters that a tab stands for.
pub const TAB: usize = 4;

/// What an operator is asked to do.
#[derive(Debug, Clone)]
pub struct Work {
    pub args: OperatorArgs,
    pub repeat: i64,
    pub register: Option<char>,
    pub ranges: Vec<Sel>,
    pub old_anchor: Pos,
    pub new_head: Option<Pos>,
}

impl Session<'_> {
    /// Says where the caret goes then.
    pub fn run_operator(&mut self, operator: Operator, work: &Work) -> Outcome<Option<Pos>> {
        let first = work.ranges[0];
        Ok(match operator {
            Operator::Change => {
                self.change(work)?;
                None
            }
            Operator::Delete => Some(self.delete(work)),
            Operator::Yank => {
                let text = self.selected_text();
                let to = if self.vim.state.is_visual {
                    self.vim.state.sel.start().min(first.start())
                } else {
                    work.old_anchor
                };
                let is_block = self.vim.state.is_block;
                self.keep(
                    work.register,
                    Taken::Copied,
                    &text,
                    work.args.linewise,
                    is_block,
                );
                Some(to)
            }
            Operator::Indent(direction) => self.shift(direction, work),
            Operator::IndentAnew => {
                self.run(|editor| editor.indent(Indenting::Anew));
                Some(self.to_text(first.anchor.line))
            }
            Operator::HardWrap => {
                let from = first.anchor.line;
                let to = first.head.line - i64::from(work.args.linewise);
                let mut end = self.wrap_lines(from.min(to), from.max(to));
                if end > from && work.args.linewise {
                    end -= 1;
                }
                Some(if work.args.keeps_caret {
                    work.old_anchor
                } else {
                    Pos::new(end, 0)
                })
            }
            Operator::ToLower => self.rewrite(work, str::to_lowercase),
            Operator::ToUpper => self.rewrite(work, str::to_uppercase),
            Operator::ToggleCase => {
                self.rewrite(work, |text| text.chars().flat_map(toggled).collect())
            }
            Operator::Rot13 => self.rewrite(work, |text| text.chars().map(rotated).collect()),
        })
    }

    /// Puts a text into a register, and for `+` on the clipboard.
    pub fn keep(&mut self, name: Option<char>, taken: Taken, text: &str, lines: bool, block: bool) {
        self.shared.registers.push(name, taken, text, lines, block);
        if name == Some('+') {
            let is_cut_short = lines && !text.ends_with('\n');
            self.editor
                .copy(&format!("{text}{}", if is_cut_short { "\n" } else { "" }));
        }
    }

    fn change(&mut self, work: &Work) -> Outcome<()> {
        let Sel {
            mut anchor,
            mut head,
        } = work.ranges[0];
        let mut text;
        let to = if !self.vim.state.is_visual {
            text = self.range_text(anchor, head);
            let last = self.vim.state.last_edit.as_ref().map(|last| last.borrow());
            let goes_by_words = last.is_some_and(|last| {
                last.motion == Some(Motion::ByWords)
                    && last.motion_args.is_some_and(|args| args.forward)
            });
            if goes_by_words && !is_blank(&text) {
                let kept = text.trim_end_matches(is_space_char).len();
                head.ch -= units::count(&text[kept..]);
                text.truncate(kept);
            }
            if work.args.linewise {
                anchor = self.to_text(anchor.line);
                if head.line > anchor.line {
                    head = Pos::new(head.line - 1, FAR);
                }
            }
            self.replace("", anchor, head);
            anchor
        } else if work.args.full_line {
            self.select_one(Sel::new(anchor, Pos::new(head.line - 1, FAR)));
            text = self.selected_text();
            self.replace_selection("");
            anchor
        } else {
            text = self.selected_text();
            self.exchange_selection("");
            work.ranges[0].start()
        };
        let is_block = work.ranges.len() > 1;
        self.keep(
            work.register,
            Taken::Removed,
            &text,
            work.args.linewise,
            is_block,
        );
        self.enter_insert(&InsertMode {
            head: Some(to),
            ..InsertMode::default()
        })
    }

    pub fn delete(&mut self, work: &Work) -> Pos {
        let is_block = self.vim.state.is_block;
        let lines = work.args.linewise;
        let (text, to) = if is_block {
            let text = self.selected_text();
            self.exchange_selection("");
            (text, work.ranges[0].start())
        } else {
            let Sel { mut anchor, head } = work.ranges[0];
            let is_last = anchor.line == self.last_line() && anchor.line == head.line - 1;
            if lines && is_last {
                anchor = if anchor.line == 0 {
                    Pos::new(0, 0)
                } else {
                    Pos::new(anchor.line - 1, self.line_len(anchor.line - 1))
                };
            }
            let text = self.range_text(anchor, head);
            self.replace("", anchor, head);
            let to = if lines {
                self.to_text(anchor.line)
            } else {
                anchor
            };
            (text, to)
        };
        self.keep(work.register, Taken::Removed, &text, lines, is_block);
        self.clip(to, None)
    }

    fn shift(&mut self, direction: Direction, work: &Work) -> Option<Pos> {
        let repeat = if self.vim.state.is_visual {
            work.repeat.max(1)
        } else {
            1
        };
        if !self.vim.state.is_block {
            let indenting = match direction {
                Direction::Ahead => Indenting::More,
                Direction::Back => Indenting::Less,
            };
            for _ in 0..repeat {
                self.run(|editor| editor.indent(indenting));
            }
            return Some(self.to_text(work.ranges[0].anchor.line));
        }
        let mut caret = None;
        for range in work.ranges.iter().rev() {
            let start = range.start();
            caret = Some(start);
            if direction == Direction::Ahead {
                self.replace(&" ".repeat(TAB * repeat as usize), start, start);
                continue;
            }
            let line = self.line(start.line);
            let mut end = start.ch;
            for _ in 0..repeat {
                if line.is(end, '\t') {
                    end += 1;
                    continue;
                }
                let spaces = (0..TAB as i64).take_while(|space| line.is(end + space, ' '));
                let spaces = spaces.count() as i64;
                if spaces == 0 {
                    break;
                }
                end += spaces;
            }
            self.replace("", start, Pos::new(start.line, end));
        }
        caret
    }

    fn rewrite(&mut self, work: &Work, rewritten: impl Fn(&str) -> String) -> Option<Pos> {
        let text = rewritten(&self.selected_text());
        self.exchange_selection(&text);
        let Sel { anchor, head } = work.ranges[0];
        if work.args.moves_caret {
            work.new_head
        } else if !work.args.linewise {
            Some(anchor.min(head))
        } else if !self.vim.state.is_visual && anchor.line + 1 == head.line {
            Some(self.to_text(work.old_anchor.line))
        } else {
            Some(work.old_anchor)
        }
    }

    /// Breaks lines that are too long, and joins those that are too short.
    fn wrap_lines(&mut self, from: i64, to: i64) -> i64 {
        let most = self.vim.text_width.unwrap_or(80);
        let (mut row, mut end) = (from, to);
        while row <= end {
            let text = self.line_string(row);
            let line = Line::new(&text);
            if line.len() > most {
                if let Some((start, stop)) = find_space(&line, most) {
                    let indent = line.slice(0, line.text_start());
                    self.replace(
                        &format!("\n{indent}"),
                        Pos::new(row, start),
                        Pos::new(row, stop),
                    );
                }
                end += 1;
            } else if !is_blank(&text) && row != end {
                let next = self.line_string(row + 1);
                if !is_blank(&next) {
                    let kept = text.trim_end_matches(is_space_char);
                    let kept_len = units::count(kept);
                    let trimmed = next.trim_start_matches(is_space_char);
                    let merged = Line::new(&format!("{kept} {trimmed}"));
                    let space = find_space(&merged, most);
                    if space.is_some_and(|(start, _)| start > kept_len) || merged.len() < most {
                        let indent = units::count(&next) - units::count(trimmed);
                        self.replace(" ", Pos::new(row, kept_len), Pos::new(row + 1, indent));
                        row -= 1;
                        end -= 1;
                    } else if kept_len < line.len() {
                        self.replace("", Pos::new(row, kept_len), Pos::new(row, line.len()));
                    }
                }
            }
            row += 1;
        }
        row
    }
}

/// The spaces where a line can be broken.
fn find_space(line: &Line, most: i64) -> Option<(i64, i64)> {
    if line.len() < most {
        return None;
    }
    let is_space = |ch: i64| line.at(ch).is_some_and(is_space);
    // How far spaces go on from a place, and how far they go back to it.
    let after = |from: i64| {
        (from..line.len())
            .find(|ch| !is_space(*ch))
            .unwrap_or(line.len())
    };
    let before = |to: i64| {
        (0..to)
            .rev()
            .find(|ch| !is_space(*ch))
            .map_or(0, |ch| ch + 1)
    };
    let mut start = before(most);
    let mut end = most;
    let next = after(most);
    if start == most || start == 0 {
        // Nothing at the start counts as something.
        start = 0;
    }
    if next > most {
        if start == 0 {
            start = most;
        }
        end = next;
    }
    if start != 0 {
        return Some((start, end));
    }
    let word = (0..most).rev().find(|ch| is_space(*ch));
    if let Some(space) = word.filter(|_| !is_space(most - 1)) {
        let first = before(space + 1);
        if first > 5 {
            return Some((first, space + 1));
        }
    }
    let space = (most..line.len()).find(|ch| is_space(*ch))?;
    Some((space, after(space)))
}

fn toggled(letter: char) -> Vec<char> {
    if letter.len_utf16() > 1 {
        vec![letter]
    } else if is_upper(letter) {
        letter.to_lowercase().collect()
    } else {
        letter.to_uppercase().collect()
    }
}

fn rotated(letter: char) -> char {
    let turn = |first: u8| char::from(first + (letter as u8 - first + 13) % 26);
    match letter {
        'A'..='Z' => turn(b'A'),
        'a'..='z' => turn(b'a'),
        _ => letter,
    }
}
