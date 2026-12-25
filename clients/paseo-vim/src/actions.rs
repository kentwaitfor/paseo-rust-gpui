//! Commands that are neither motions nor operators.

use crate::editor::{Direction, Indenting, PlainKey};
use crate::keymap::{Action, InsertAt, Position, Shape};
use crate::operators::TAB;
use crate::places::{Pos, Sel};
use crate::registers::{Register, Typed, is_register};
use crate::session::{Ranges, Session};
use crate::state::{Fault, Mode, Outcome};
use crate::units::{self, FAR, is_space_char};

#[derive(Debug, Clone, Copy, Default)]
pub struct ActionArgs {
    pub repeat: i64,
    pub repeat_is_explicit: bool,
    pub register: Option<char>,
    pub letter: Option<char>,
}

/// How the insert mode begins.
#[derive(Debug, Clone, Copy, Default)]
pub struct InsertMode {
    pub at: Option<InsertAt>,
    pub head: Option<Pos>,
    pub repeat: i64,
    pub overwrites: bool,
}

/// How a register is put into the text.
#[derive(Debug, Clone, Copy)]
pub struct Pasting {
    pub after: bool,
    pub matches_indent: bool,
    pub repeat: i64,
    pub register: Option<char>,
}

impl Session<'_> {
    pub fn act(&mut self, action: Action, args: &ActionArgs) -> Outcome<()> {
        match action {
            Action::WalkJumpList(direction) => {
                if self.vim.state.is_visual {
                    return Ok(());
                }
                let offset = match direction {
                    Direction::Ahead => args.repeat,
                    Direction::Back => -args.repeat,
                };
                let caret = self.head();
                let to = self.shared.jumps.go(offset, caret);
                let to = to.and_then(|mark| mark.find());
                self.set_caret(to.unwrap_or_else(|| self.head()));
            }
            Action::Scroll(direction) => self.scroll(direction, args.repeat),
            Action::ScrollToCaret(position) => self.scroll_to_caret(position),
            Action::ReplayMacro => {
                let mut name = args.letter;
                if name == Some('@') {
                    name = self.shared.macros.latest;
                } else {
                    self.shared.macros.latest = name;
                }
                for _ in 0..args.repeat {
                    self.replay(name)?;
                }
            }
            Action::RecordMacro => {
                if let Some(name) = args.letter.filter(|name| is_register(*name)) {
                    self.shared.registers.get(Some(name)).clear();
                    self.shared.macros.latest = Some(name);
                    let id = self.show_recording(name);
                    self.shared.macros.recording = Some(id);
                }
            }
            Action::ToggleOverwrite => {
                self.vim.overwrites = !self.vim.overwrites;
                let is_on = self.vim.overwrites;
                self.set_mode(if is_on { Mode::Replace } else { Mode::Insert });
            }
            Action::Insert(at) => {
                return self.enter_insert(&InsertMode {
                    at: Some(at),
                    repeat: args.repeat,
                    ..InsertMode::default()
                });
            }
            Action::Overwrite => {
                return self.enter_insert(&InsertMode {
                    overwrites: true,
                    repeat: args.repeat,
                    ..InsertMode::default()
                });
            }
            Action::NewLine(direction) => return self.open_line(direction, args.repeat),
            Action::ToggleVisual(shape) => return self.toggle_visual(shape, args.repeat),
            Action::Reselect => return self.reselect(),
            Action::JoinLines { keeps_spaces } => {
                return self.join_lines(args.repeat, keeps_spaces);
            }
            Action::Paste {
                after,
                matches_indent,
            } => {
                let pasting = Pasting {
                    after,
                    matches_indent,
                    repeat: args.repeat,
                    register: args.register,
                };
                if args.register == Some('+') {
                    self.vim.wants_clipboard = Some(pasting);
                } else {
                    let text = self.shared.registers.get(args.register).text();
                    return self.paste(&pasting, text);
                }
            }
            Action::Undo => self.operate(false, |vim| {
                for _ in 0..args.repeat {
                    vim.walk_history(Direction::Back);
                }
                let start = vim.selection().start();
                vim.set_caret(vim.clip(start, None));
            }),
            Action::Redo => {
                for _ in 0..args.repeat {
                    self.walk_history(Direction::Ahead);
                }
            }
            Action::SetRegister => self.vim.state.input.borrow_mut().register = args.letter,
            Action::InsertRegister => {
                let text = self.shared.registers.get(args.letter).text();
                if !text.is_empty() {
                    self.replace_selection(&text);
                }
            }
            Action::OneNormalCommand => {
                self.leave_insert(true)?;
                self.vim.state.returns_to_insert = true;
                self.vim.returning += 1;
            }
            Action::SetMark => {
                if let Some(name) = args.letter {
                    self.set_mark(name, self.head());
                }
            }
            Action::Replace => return self.replace_letters(args),
            Action::Increment { increases } => {
                let by = if increases { args.repeat } else { -args.repeat };
                return self.increment(by);
            }
            Action::RepeatLastEdit => return self.repeat_again(args),
            Action::IndentLine(direction) => {
                let indenting = match direction {
                    Direction::Ahead => Indenting::More,
                    Direction::Back => Indenting::Less,
                };
                self.run(|editor| editor.indent(indenting));
            }
        }
        Ok(())
    }

    fn scroll(&mut self, direction: Direction, repeat: i64) {
        if self.vim.state.is_visual {
            return;
        }
        let page = self.editor.page();
        let mut caret = self.head();
        let spot = self.spot(caret);
        let delta = page.line_height * repeat as f64;
        let to = if direction == Direction::Ahead {
            let to = page.top + delta;
            if to > spot.top {
                caret.line += ((to - spot.top) / page.line_height).ceil() as i64;
                self.set_caret(caret);
                self.spot(caret).top
            } else {
                to
            }
        } else {
            let to = page.top - delta;
            let bottom = to + page.height;
            if bottom < spot.bottom {
                caret.line += (-(spot.bottom - bottom) / page.line_height).floor() as i64;
                self.set_caret(caret);
                self.spot(caret).bottom - self.editor.page().height
            } else {
                to
            }
        };
        self.editor.scroll_to(None, Some(to));
    }

    fn scroll_to_caret(&mut self, position: Position) {
        let line = self.head().line;
        let spot = self.spot(Pos::new(line, 0));
        let height = self.editor.page().height;
        let to = match position {
            Position::Top => spot.top,
            Position::Center => spot.bottom - height / 2.0,
            Position::Bottom => {
                let last = self.spot(Pos::new(line, self.line_len(line) - 1));
                spot.top - height + (last.bottom - spot.top)
            }
        };
        self.editor.scroll_to(None, Some(to));
    }

    // Inserting.

    /// Goes on with inserting at a place.
    pub fn insert_at(&mut self, head: Pos) {
        // Without something selected nothing can go wrong.
        let _ = self.enter_insert(&InsertMode {
            head: Some(head),
            ..InsertMode::default()
        });
    }

    pub fn enter_insert(&mut self, how: &InsertMode) -> Outcome<()> {
        if !self.editor.can_change() {
            return Ok(());
        }
        self.vim.state.is_inserting = true;
        self.vim.state.insert_repeat = Some(how.repeat.max(1));
        let Sel { anchor, head: end } = self.vim.state.sel;
        let (is_visual, is_block) = (self.vim.state.is_visual, self.vim.state.is_block);
        let mut head = how.head.unwrap_or_else(|| self.head());
        match how.at {
            None => {}
            Some(InsertAt::LineEnd) => head.ch = self.line_len(head.line),
            Some(InsertAt::LineStart) => head.ch = 0,
            Some(InsertAt::AfterLetter) => head = self.whole_letters(head, head.beside(1)),
            Some(InsertAt::FirstLetter) => {
                head = self.whole_letters(head, self.to_text(head.line));
            }
            Some(InsertAt::StartOfSelected | InsertAt::EndOfSelected) if !is_visual => {
                return Ok(());
            }
            Some(InsertAt::StartOfSelected) => {
                head = if is_block {
                    Pos::new(end.line.min(anchor.line), end.ch.min(anchor.ch))
                } else if end.line < anchor.line {
                    end
                } else {
                    Pos::new(anchor.line, 0)
                };
            }
            Some(InsertAt::EndOfSelected) => {
                head = if is_block {
                    Pos::new(end.line.min(anchor.line), end.ch.max(anchor.ch) + 1)
                } else if end.line >= anchor.line {
                    end.beside(1)
                } else {
                    Pos::new(anchor.line, 0)
                };
            }
            Some(InsertAt::Here) if is_visual => return Ok(()),
            Some(InsertAt::Here) => {}
            Some(InsertAt::LastEdit) => head = self.pos(self.vim.last_edit_end),
        }
        self.vim.overwrites = how.overwrites;
        self.set_mode(if how.overwrites {
            Mode::Replace
        } else {
            Mode::Insert
        });
        if !self.shared.macros.is_playing {
            *self.vim.listeners.get_or_insert(0) += 1;
            self.vim.state.insert_end = Some(self.mark(head, true));
            self.vim.notes_deletions = true;
        }
        if self.vim.state.is_visual {
            self.leave_visual(true)?;
        }
        // The original selects a place in every line of a block, but the editor keeps the first only.
        self.select_one(Sel::new(head, head));
        Ok(())
    }

    fn open_line(&mut self, direction: Direction, repeat: i64) -> Outcome<()> {
        self.vim.state.is_inserting = true;
        let line = self.head().line;
        if line == 0 && direction == Direction::Back {
            self.replace("\n", Pos::new(0, 0), Pos::new(0, 0));
            self.set_caret(Pos::new(0, 0));
        } else {
            let line = if direction == Direction::Ahead {
                line
            } else {
                line - 1
            };
            self.set_caret(Pos::new(line, self.line_len(line)));
            self.break_line();
        }
        self.enter_insert(&InsertMode {
            repeat,
            ..InsertMode::default()
        })
    }

    pub fn leave_insert(&mut self, keeps_caret: bool) -> Outcome<()> {
        let is_playing = self.shared.macros.is_playing;
        if !is_playing {
            if let Some(listeners) = &mut self.vim.listeners {
                *listeners = listeners.saturating_sub(1);
            }
            self.vim.state.insert_end = None;
            self.vim.notes_deletions = false;
            if let Some(repeat) = self.vim.state.insert_repeat.filter(|repeat| *repeat > 1) {
                self.do_again(repeat - 1, true)?;
                // Opening the third line counts anew, so this is 1 after `3o`.
                let repeat = self.vim.state.insert_repeat;
                match &self.vim.state.last_edit {
                    Some(last) => last.borrow_mut().repeat = repeat,
                    None => {
                        let error = "TypeError: Cannot set properties of undefined \
                                     (setting 'repeatOverride')";
                        return Err(Fault(error.to_owned()));
                    }
                }
            }
        }
        self.vim.state.insert_repeat = None;
        self.vim.state.is_inserting = false;
        if !keeps_caret {
            self.set_caret(self.head().beside(-1));
        }
        self.vim.overwrites = false;
        let typed = self
            .shared
            .macros
            .inserted
            .changes
            .borrow()
            .iter()
            .map(written)
            .collect::<String>();
        self.shared
            .registers
            .get(Some('.'))
            .set(&typed, false, false);
        self.set_mode(Mode::Normal);
        if self.shared.macros.recording.is_some() && !is_playing {
            let inserted = self.shared.macros.inserted.clone();
            let latest = self.shared.macros.latest;
            self.shared.registers.get(latest).inserted.push(inserted);
        }
        Ok(())
    }

    // Selecting.

    fn toggle_visual(&mut self, shape: Shape, repeat: i64) -> Outcome<()> {
        let (is_line, is_block) = (shape == Shape::Lines, shape == Shape::Block);
        let state = &mut self.vim.state;
        if state.is_visual && state.is_line == is_line && state.is_block == is_block {
            return self.leave_visual(true);
        }
        let was_visual = state.is_visual;
        state.is_visual = true;
        state.is_line = is_line;
        state.is_block = is_block;
        if was_visual {
            self.set_mode(Mode::Visual);
            self.show_selection();
            return Ok(());
        }
        let anchor = self.head();
        let head = self.clip(Pos::new(anchor.line, anchor.ch + repeat - 1), None);
        let head = self.whole_letters(anchor, head);
        self.vim.state.sel = Sel::new(anchor, head);
        self.set_mode(Mode::Visual);
        self.show_selection();
        self.mark_selection(anchor, head);
        Ok(())
    }

    fn reselect(&mut self) -> Outcome<()> {
        let last = self.vim.state.last_selection.clone();
        if self.vim.state.is_visual {
            self.remember_selection()?;
        }
        let Some(last) = last else { return Ok(()) };
        let (Some(anchor), Some(head)) = (last.anchor.find(), last.head.find()) else {
            return Ok(());
        };
        let state = &mut self.vim.state;
        state.sel = Sel::new(anchor, head);
        state.is_visual = true;
        state.is_line = last.is_line;
        state.is_block = last.is_block;
        self.show_selection();
        self.mark_selection(anchor, head);
        self.set_mode(Mode::Visual);
        Ok(())
    }

    // Changing.

    pub fn join_lines(&mut self, repeat: i64, keeps_spaces: bool) -> Outcome<()> {
        let is_visual = self.vim.state.is_visual;
        let (first, last) = if is_visual {
            let sel = self.selection();
            (sel.start().line, sel.end().line)
        } else {
            let line = self.head().line;
            (
                line,
                self.clip(Pos::new(line + repeat.max(2) - 1, FAR), None)
                    .line,
            )
        };
        let mut ch = 0;
        for _ in first..last {
            ch = self.line_len(first);
            let next = self.line(first + 1);
            let (text, start) = if keeps_spaces {
                ("", 0)
            } else if next.text_start() == next.len() {
                ("", next.len())
            } else {
                (" ", next.text_start())
            };
            self.replace(text, Pos::new(first, ch), Pos::new(first + 1, start));
        }
        let to = self.clip(Pos::new(first, ch), None);
        if is_visual {
            self.leave_visual(false)?;
        }
        self.set_caret(to);
        Ok(())
    }

    fn replace_letters(&mut self, args: &ActionArgs) -> Outcome<()> {
        let with = args.letter.map(String::from).unwrap_or_default();
        let is_visual = self.vim.state.is_visual;
        let sel = self.selection();
        let (start, end) = if is_visual {
            (sel.start(), sel.end())
        } else {
            let most = self.line_len(sel.head.line);
            (
                sel.head,
                Pos::new(sel.head.line, (sel.head.ch + args.repeat).min(most)),
            )
        };
        let end = self.whole_letters(start, end);
        if with == "\n" {
            if !is_visual {
                self.replace("", start, end);
            }
            self.break_line();
            return Ok(());
        }
        let replaced = |text: &str, tab: usize| {
            let letters = text.chars().map(|letter| match letter {
                '\n' => "\n".to_owned(),
                '\t' => with.repeat(tab),
                _ => with.clone(),
            });
            letters.collect::<String>()
        };
        if self.vim.state.is_block {
            // The editor has one range only, so one line of it is all that the original puts there.
            let text = replaced(&self.selected_text(), TAB);
            self.exchange_selection(text.split('\n').next().unwrap_or_default());
        } else {
            let text = replaced(&self.range_text(start, end), 1);
            self.replace(&text, start, end);
        }
        if is_visual {
            self.set_caret(sel.start());
            self.leave_visual(false)?;
        } else {
            self.set_caret(end.beside(-1));
        }
        Ok(())
    }

    fn increment(&mut self, by: i64) -> Outcome<()> {
        let caret = self.head();
        let line = self.line_string(caret.line);
        let mut from = 0;
        let number = loop {
            let Some(number) = Number::find(&line, from) else {
                return Ok(());
            };
            if caret.ch < units::count(&line[..number.end]) {
                break number;
            }
            from = number.end;
        };
        let text = number.plus(by)?;
        let start = Pos::new(caret.line, units::count(&line[..number.start]));
        let end = Pos::new(caret.line, units::count(&line[..number.end]));
        self.replace(&text, start, end);
        self.set_caret(start.beside(units::count(&text) - 1));
        Ok(())
    }

    // Pasting.

    pub fn paste(&mut self, how: &Pasting, mut text: String) -> Outcome<()> {
        let mut caret = self.head();
        if text.is_empty() {
            return Ok(());
        }
        let Register {
            linewise,
            blockwise,
            ..
        } = *self.shared.registers.get(how.register);
        if how.matches_indent {
            text = indented_like(&text, &self.line_string(caret.line));
        }
        if how.repeat > 1 {
            text = text.repeat(how.repeat as usize);
        }
        let is_visual = self.vim.state.is_visual;
        let mut lines = Vec::new();
        if blockwise {
            lines = text.split('\n').map(str::to_owned).collect();
            if linewise {
                lines.pop();
            }
            for line in lines.iter_mut().filter(|line| line.is_empty()) {
                " ".clone_into(line);
            }
            caret.ch += i64::from(how.after);
            caret.ch = caret.ch.min(self.line_len(caret.line));
        } else if linewise {
            let mut inner = text.clone();
            inner.pop();
            if is_visual {
                text = if self.vim.state.is_line {
                    inner
                } else {
                    format!("\n{inner}\n")
                };
            } else if how.after {
                text = format!("\n{inner}");
                caret.ch = self.line_len(caret.line);
            } else {
                caret.ch = 0;
            }
        } else {
            caret.ch += i64::from(how.after);
        }
        let to = if is_visual {
            self.paste_over(&text, linewise, blockwise)?
        } else if blockwise {
            self.paste_block(caret, &lines);
            caret
        } else {
            self.replace(&text, caret, caret);
            if linewise {
                self.to_text(if how.after {
                    caret.line + 1
                } else {
                    caret.line
                })
            } else if text.contains('\n') {
                caret
            } else {
                caret.beside(units::count(&text) - i64::from(how.after))
            }
        };
        if is_visual {
            self.leave_visual(false)?;
        }
        self.set_caret(to);
        Ok(())
    }

    fn paste_over(&mut self, text: &str, linewise: bool, blockwise: bool) -> Outcome<Pos> {
        self.vim.state.last_pasted = Some(text.to_owned());
        let sel = self.selection();
        let (start, end) = (sel.start(), sel.end());
        let kept = self
            .vim
            .state
            .last_selection
            .as_ref()
            .and_then(|last| last.head.find());
        let selected = self.selected_text();
        self.shared.registers.get(None).set(&selected, false, false);
        let mut to = start;
        if blockwise {
            self.exchange_selection("");
            self.set_caret(start);
            // The original takes the letters of the text for its lines, and the first of them for the first line.
            self.select_block(Pos::new(start.line + units::count(text) - 1, start.ch));
            let first = text.chars().next().map(String::from).unwrap_or_default();
            self.exchange_selection(&first);
        } else if self.vim.state.is_block {
            self.exchange_selection("");
            self.set_caret(start);
            self.replace(text, start, start);
        } else {
            self.replace(text, start, end);
            let whole = self.editor.text();
            let Some(at) = (self.index(start) + text.len()).checked_sub(1) else {
                // The first line was replaced by an empty one.
                let len = units::count(whole);
                return Err(Fault(format!(
                    "RangeError: Invalid position -1 in document of length {len}"
                )));
            };
            to = self.pos(whole.floor_char_boundary(at));
        }
        if let Some(kept) = kept {
            let mark = self.mark(kept, false);
            if let Some(last) = &mut self.vim.state.last_selection {
                last.head = mark;
            }
        }
        if linewise {
            to.ch = 0;
        }
        Ok(to)
    }

    fn paste_block(&mut self, caret: Pos, lines: &[String]) {
        self.set_caret(caret);
        for offset in 0..lines.len() as i64 {
            let line = caret.line + offset;
            if line > self.last_line() {
                self.replace("\n", Pos::new(line, 0), Pos::new(line, 0));
            }
            let len = self.line_len(line);
            if len < caret.ch {
                self.set_caret(Pos::new(line, len));
                let here = self.head();
                self.replace(&" ".repeat((caret.ch - len) as usize), here, here);
            }
        }
        self.set_caret(caret);
        self.select_block(Pos::new(caret.line + lines.len() as i64 - 1, caret.ch));
        let first = lines.first().map(String::as_str).unwrap_or_default();
        self.exchange_selection(first);
    }

    /// Selects a rectangle from what is selected to a place. The editor keeps the first line of it only.
    fn select_block(&mut self, end: Pos) {
        let head = self.within(end);
        let is_clipped = head != end;
        let range = self.selection();
        let was_empty = range.head == range.anchor;
        let base = range.anchor;
        let (mut from, mut to) = (base.ch, head.ch);
        let before = range.head.ch - from;
        let now = to - from;
        if before > 0 && now <= 0 {
            from += 1;
            to -= i64::from(!is_clipped);
        } else if before < 0 && now >= 0 {
            from -= 1;
            to += i64::from(!was_empty);
        } else if before < 0 && now == -1 {
            from -= 1;
            to += 1;
        }
        let lines = base.line.min(head.line)..=base.line.max(head.line);
        let range = |line| Sel::new(Pos::new(line, from), Pos::new(line, to));
        self.select_ranges(&Ranges {
            all: lines.map(range).collect(),
            primary: 0,
        });
    }

    // Doing it again.

    fn replay(&mut self, name: Option<char>) -> Outcome<()> {
        if name == Some(':') {
            let register = self.shared.registers.get(name);
            let command = register.keys.borrow().first().cloned().unwrap_or_default();
            if !command.is_empty() {
                self.run_command(&command, None)?;
            }
            self.shared.macros.is_playing = false;
            return Ok(());
        }
        self.shared.macros.is_playing = true;
        let register = self.shared.registers.get(name);
        let keys = register.keys.clone();
        self.shared.macros.queries = register.queries.clone().into();
        let (mut at, mut inserted) = (0, 0);
        loop {
            let text = keys.borrow().get(at).cloned();
            let Some(text) = text else { break };
            at += 1;
            let mut rest = text.as_str();
            while let Some(key) = crate::pattern::next_key(&mut rest) {
                self.handle(key, crate::dispatch::Origin::Macro)?;
                if self.vim.state.is_inserting {
                    let all = &self.shared.registers.get(name).inserted;
                    let next = all.get(inserted).cloned();
                    inserted += 1;
                    let Some(next) = next else {
                        let error = "TypeError: Cannot read properties of undefined \
                                     (reading 'changes')";
                        return Err(Fault(error.to_owned()));
                    };
                    self.shared.macros.inserted.changes = next.changes;
                    self.repeat_inserted(1)?;
                    self.leave_insert(false)?;
                }
            }
        }
        self.shared.macros.is_playing = false;
        Ok(())
    }

    fn repeat_again(&mut self, args: &ActionArgs) -> Outcome<()> {
        let Some(last) = self.vim.state.last_edit.clone() else {
            return Ok(());
        };
        let mut repeat = args.repeat;
        if args.repeat_is_explicit {
            last.borrow_mut().repeat = Some(repeat);
        } else {
            repeat = last
                .borrow()
                .repeat
                .filter(|repeat| *repeat != 0)
                .unwrap_or(repeat);
        }
        self.do_again(repeat, false)
    }

    /// Does the last command again, and what was inserted then. While inserting it is that only.
    fn do_again(&mut self, repeat: i64, while_inserting: bool) -> Outcome<()> {
        self.shared.macros.is_playing = true;
        let action = self.vim.state.last_action.clone();
        let input = self.vim.state.input.clone();
        if let Some(last) = &self.vim.state.last_edit {
            self.vim.state.input = last.clone();
        }
        let interlaces = action.as_ref().is_some_and(|action| action.interlaces);
        let times = if interlaces {
            repeat
        } else {
            i64::from(!while_inserting)
        };
        for _ in 0..times {
            match &action {
                Some(action) => self.process_deed(action)?,
                None => self.eval_input()?,
            }
            if interlaces {
                self.repeat_typed(1, action.is_some())?;
            }
        }
        if !interlaces {
            self.repeat_typed(repeat, action.is_some())?;
        }
        self.vim.state.input = input;
        if self.vim.state.is_inserting && !while_inserting {
            self.leave_insert(false)?;
        }
        self.shared.macros.is_playing = false;
        Ok(())
    }

    fn repeat_typed(&mut self, repeat: i64, is_action: bool) -> Outcome<()> {
        if self.shared.macros.inserted.changes.borrow().is_empty() {
            return Ok(());
        }
        self.repeat_inserted(if is_action { repeat } else { 1 })
    }

    fn repeat_inserted(&mut self, repeat: i64) -> Outcome<()> {
        let changes = self.shared.macros.inserted.changes.clone();
        let head = self.head();
        let is_block = self.shared.macros.block_height != 0;
        if self.shared.macros.block_height < 0 {
            // The block was selected from below, and the original cannot go through that.
            return Err(Fault(
                "RangeError: A selection needs at least one range".to_owned(),
            ));
        }
        // The editor keeps one place of a block, so there is one round.
        let repeat = if is_block { 1 } else { repeat };
        if is_block {
            self.set_caret(head);
        }
        for round in 0..repeat {
            if is_block {
                self.set_caret(Pos::new(head.line + round, head.ch));
            }
            let mut at = 0;
            loop {
                let change = changes.borrow().get(at).cloned();
                let Some(change) = change else { break };
                at += 1;
                match change {
                    Typed::Key(key) => self.press_plain(key),
                    Typed::Text(text) => self.replace_selection(&text),
                    Typed::Over(text) => {
                        let start = self.head();
                        let end = start.beside(units::count(&text));
                        self.replace(&text, start, end);
                        self.set_caret(end);
                    }
                    Typed::Around(text, offset) => {
                        let start = self.head();
                        self.replace(&text, start, start);
                        self.set_caret(start.beside(units::count(&text) - offset));
                    }
                }
            }
        }
        if is_block {
            self.set_caret(head.beside(1));
        }
        Ok(())
    }

    // Writing down what is done.

    pub fn record_key(&mut self, key: &str) {
        if !self.shared.macros.is_playing {
            let latest = self.shared.macros.latest;
            self.shared.registers.get(latest).push(key, false);
        }
    }

    pub fn note_changes(&mut self, texts: &[String]) {
        if self.shared.macros.is_playing {
            return;
        }
        for text in texts {
            self.shared.macros.inserted.expects_move = true;
            self.forget_if_moved();
            if text.is_empty() {
                continue;
            }
            let typed = if self.vim.overwrites && !text.contains('\n') {
                Typed::Over(text.clone())
            } else {
                self.typed_around(text)
                    .unwrap_or_else(|| Typed::Text(text.clone()))
            };
            self.shared.macros.inserted.changes.borrow_mut().push(typed);
        }
    }

    /// What was put in closes something, and the caret is before that.
    fn typed_around(&self, text: &str) -> Option<Typed> {
        let len = units::count(text);
        let end = self.vim.state.insert_end.as_ref()?.find()?;
        let caret = self.head();
        let offset = end.ch - caret.ch;
        let is_inside = len > 1 && end.line == caret.line && offset > 0 && offset < len;
        is_inside.then(|| Typed::Around(text.to_owned(), offset))
    }

    fn forget_if_moved(&mut self) {
        if std::mem::take(&mut self.shared.macros.starts_anew) {
            self.shared.macros.inserted.changes = Default::default();
        }
    }

    pub fn note_deletion(&mut self, key: PlainKey) {
        self.forget_if_moved();
        self.shared
            .macros
            .inserted
            .changes
            .borrow_mut()
            .push(Typed::Key(key));
    }
}

fn written(typed: &Typed) -> String {
    match typed {
        Typed::Text(text) | Typed::Over(text) => text.clone(),
        // The original makes a text of a list and of an object this way.
        Typed::Around(text, offset) => format!("{text},{offset}"),
        Typed::Key(_) => "[object Object]".to_owned(),
    }
}

/// Moves lines in or out until the first one is as far as another line.
fn indented_like(text: &str, line: &str) -> String {
    let width = |spaces: &str| {
        let widths = spaces.chars().map(|space| match space {
            '\t' => TAB as i64,
            ' ' => 1,
            _ => 0,
        });
        widths.sum::<i64>()
    };
    let start = |text: &str| text.len() - text.trim_start_matches(is_space_char).len();
    let indent = width(&line[..start(line)]);
    let first = width(&text[..start(text)]);
    let kept = text.strip_suffix('\n').unwrap_or(text);
    let mut out = String::new();
    let mut at = 0;
    loop {
        // Empty lines count as space before the next one.
        let end = at + start(&kept[at..]);
        let new = indent + width(&kept[at..end]) - first;
        out += &" ".repeat(new.max(0) as usize);
        if kept[at..end].contains('\n') && kept[..end].ends_with('\n') {
            // Where the line starts right after them, the original looks once more and finds no space.
            out += &" ".repeat((indent - first).max(0) as usize);
        }
        let Some(line_end) = kept[end..].find('\n') else {
            out += &kept[end..];
            break;
        };
        at = end + line_end + 1;
        out += &kept[end..at];
    }
    if kept.len() < text.len() {
        out.push('\n');
    }
    out
}

/// A number in a line, as the original finds it.
#[derive(Debug, Clone)]
struct Number {
    start: usize,
    end: usize,
    is_negative: bool,
    /// `0x`, `0b` or `0`.
    prefix: String,
    digits: String,
}

impl Number {
    fn find(line: &str, from: usize) -> Option<Self> {
        let starts = line[from..].char_indices().map(|(at, _)| from + at);
        starts.into_iter().find_map(|at| Self::at(line, at))
    }

    fn at(line: &str, start: usize) -> Option<Self> {
        let rest = &line[start..];
        let unsigned = rest.strip_prefix('-').unwrap_or(rest);
        let count =
            |text: &str, is_digit: fn(&char) -> bool| text.chars().take_while(is_digit).count();
        let is_prefixed = |prefix: &str| {
            unsigned
                .get(..2)
                .is_some_and(|start| start.eq_ignore_ascii_case(prefix))
        };
        let decimals = |from: usize| count(&unsigned[from..], char::is_ascii_digit);
        let (prefix, digits) =
            if is_prefixed("0x") && count(&unsigned[2..], char::is_ascii_hexdigit) > 0 {
                (2, count(&unsigned[2..], char::is_ascii_hexdigit))
            } else if is_prefixed("0b") && decimals(2) > 0 {
                (2, decimals(2))
            } else if unsigned.starts_with('0') && decimals(1) > 0 {
                (1, decimals(1))
            } else {
                (0, decimals(0))
            };
        if digits == 0 {
            return None;
        }
        Some(Self {
            start,
            end: start + (rest.len() - unsigned.len()) + prefix + digits,
            is_negative: unsigned.len() < rest.len(),
            prefix: unsigned[..prefix].to_owned(),
            digits: unsigned[prefix..prefix + digits].to_owned(),
        })
    }

    fn plus(&self, by: i64) -> Outcome<String> {
        let base = match self.prefix.to_lowercase().as_str() {
            "0b" => 2,
            "0" => 8,
            "0x" => 16,
            _ => 10,
        };
        // Digits that the base does not have end the number.
        let digits: Vec<_> = self
            .digits
            .chars()
            .map_while(|digit| digit.to_digit(base))
            .collect();
        let number = if digits.is_empty() {
            "NaN".to_owned()
        } else {
            let value = digits.iter().fold(0.0, |value, digit| {
                value * f64::from(base) + f64::from(*digit)
            });
            let value = if self.is_negative { -value } else { value };
            in_base(value + by as f64, base)
        };
        let padding = if self.prefix.is_empty() {
            0
        } else {
            self.digits.len() as i64 - number.len() as i64 + i64::from(self.is_negative)
        };
        // One less than nothing is nothing still, but two less is an error.
        if padding < -1 {
            return Err(Fault("RangeError: Invalid array length".to_owned()));
        }
        let zeros = "0".repeat(padding.max(0) as usize);
        Ok(match number.strip_prefix('-') {
            Some(number) => format!("-{}{zeros}{number}", self.prefix),
            None => format!("{}{zeros}{number}", self.prefix),
        })
    }
}

fn in_base(value: f64, base: u32) -> String {
    if base == 10 {
        return if value == 0.0 {
            "0".to_owned()
        } else {
            value.to_string()
        };
    }
    let mut left = value.abs() as u128;
    let mut digits = Vec::new();
    while left > 0 || digits.is_empty() {
        digits.extend(char::from_digit((left % u128::from(base)) as u32, base));
        left /= u128::from(base);
    }
    if value < 0.0 {
        digits.push('-');
    }
    digits.iter().rev().collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_grow() {
        let plus = |line: &str, by| Number::find(line, 0).map(|number| number.plus(by));
        let is = |line, by, text: &str| assert_eq!(plus(line, by), Some(Ok(text.to_owned())));
        is("a 9", 1, "10");
        is("-1", 2, "1");
        is("0x0f", 1, "0x10");
        is("007", 1, "010");
        is("0b01", 1, "0b10");
        is("089", 1, "0NaN");
        assert!(matches!(plus("0x1", 4096), Some(Err(_))));
    }

    #[test]
    fn pasted_lines_are_indented() {
        assert_eq!(indented_like("  a\n    b\n", "x"), "a\n  b\n");
        assert_eq!(
            indented_like("a\n\n b", "  x"),
            "  a\n b".replace(" b", "   b")
        );
    }
}
