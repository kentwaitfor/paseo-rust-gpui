//! Finds out what the keys mean, and does it.

use std::cell::RefCell;
use std::rc::Rc;
use std::time::Duration;

use crate::editor::PlainKey;
use crate::keymap::{
    Action, Command, Context, Deed, Fit, Motion, MotionArgs, Operator, OperatorArgs, Shape, fit,
    takes_any, takes_letter,
};
use crate::keys::{browser_key, only_letter};
use crate::pattern::next_key;
use crate::places::{Pos, Sel};
use crate::session::Session;
use crate::state::{Fault, Input, Outcome, Over, Queue, Setting};
use crate::units::is_far;

/// Keys that press keys that press keys are not followed any deeper.
const DEEPEST: u32 = 100;

/// Who pressed a key.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Origin {
    Person,
    Mapping,
    Macro,
}

/// What a motion says.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Moved {
    To(Pos),
    Range(Pos, Pos),
}

enum Match {
    None,
    Partial {
        takes_literal: bool,
    },
    /// The last key cannot be what is needed there.
    Refused,
    Full(Rc<Command>),
}

/// What is there to do after a key.
enum Next {
    Unknown,
    Waits,
    Run(Rc<Command>),
}

impl Session<'_> {
    /// Says whether the key was taken.
    pub fn handle(&mut self, key: &str, origin: Origin) -> Outcome<bool> {
        self.deeper(|vim| vim.handle_key(key, origin))
    }

    /// Mappings, recordings and commands that call themselves end somewhere.
    pub fn deeper<T>(&mut self, act: impl FnOnce(&mut Self) -> Outcome<T>) -> Outcome<T> {
        if self.depth > DEEPEST {
            let error = "RangeError: Maximum call stack size exceeded";
            return Err(Fault(error.to_owned()));
        }
        self.depth += 1;
        let result = act(self);
        self.depth -= 1;
        result
    }

    fn handle_key(&mut self, key: &str, origin: Origin) -> Outcome<bool> {
        let next = if self.vim.state.is_inserting {
            self.next_while_inserting(key)?
        } else {
            self.next_command(key, origin)?
        };
        match next {
            Next::Unknown => {
                let is_option = || {
                    let inner = key
                        .strip_prefix("<A-")
                        .and_then(|key| key.strip_suffix('>'));
                    inner.is_some_and(|key| only_letter(key).is_some())
                };
                let is_key = only_letter(key).is_some() || self.shared.is_mac && is_option();
                Ok(!self.vim.state.is_inserting && is_key)
            }
            Next::Waits => Ok(true),
            Next::Run(command) => self.operate(true, |vim| {
                let result = match &command.deed {
                    Deed::Keys(keys) => {
                        vim.follow_keys(keys, Some(Rc::as_ptr(&command) as usize), command.is_plain)
                    }
                    _ => vim.process(&command),
                };
                if result.is_err() {
                    vim.start_over();
                }
                result.map(|()| true)
            }),
        }
    }

    /// Leaves the mode, if there is one to leave.
    fn escape(&mut self, key: &str) -> Outcome<bool> {
        if key != "<Esc>" {
            return Ok(false);
        }
        if self.vim.state.is_visual {
            self.leave_visual(true)?;
        } else if self.vim.state.is_inserting {
            self.leave_insert(false)?;
        } else {
            return Ok(false);
        }
        self.clear_input();
        Ok(true)
    }

    fn next_while_inserting(&mut self, key: &str) -> Outcome<Next> {
        if self.escape(key)? {
            return Ok(Next::Waits);
        }
        let input = self.vim.state.input.clone();
        input.borrow_mut().keys += key;
        let keys = input.borrow().keys.clone();
        let letter = only_letter(key);
        let queue = input.borrow().queue.clone();
        match self.match_command(&keys, Context::Insert)? {
            Match::None => {
                self.clear_input();
                Ok(Next::Unknown)
            }
            Match::Partial { takes_literal } => {
                self.vim.state.takes_literal |= takes_literal;
                let Some(letter) = letter else {
                    self.shared.escape = None;
                    return Ok(Next::Waits);
                };
                self.shared.escape = Some((self.editor.now() + self.escape_delay(), self.vim.id));
                let mut queue = queue.unwrap_or_default();
                let sel = self.selection();
                let after = i64::from(self.vim.overwrites);
                queue.inserted.push(letter);
                queue.removed += &self.range_text(sel.start(), sel.end().beside(after));
                input.borrow_mut().queue = Some(queue);
                Ok(Next::Unknown)
            }
            Match::Refused => {
                self.after_mapping(None);
                self.clear_input();
                // It is neither taken nor left alone.
                Ok(Next::Unknown)
            }
            Match::Full(command) => {
                input.borrow_mut().keys.clear();
                self.after_mapping(queue);
                Ok(Next::Run(command))
            }
        }
    }

    /// Takes back the keys of a mapping, which were written into the text.
    fn after_mapping(&mut self, queue: Option<Queue>) {
        self.vim.state.takes_literal = false;
        self.shared.escape = None;
        if let Some(queue) = queue {
            let here = self.head();
            let start = here.beside(-crate::units::count(&queue.inserted));
            self.replace(&queue.removed, start, here);
            self.shared.macros.inserted.changes.borrow_mut().pop();
        }
    }

    fn escape_delay(&self) -> Duration {
        let millis = match self.shared.options.get("insertModeEscKeysTimeout") {
            Some(Setting::Text(text)) => text.trim().parse().unwrap_or(0.0),
            _ => 0.0,
        };
        Duration::from_secs_f64((millis / 1000.0_f64).clamp(0.0, 1e6))
    }

    fn next_command(&mut self, key: &str, origin: Origin) -> Outcome<Next> {
        if let Some(recording) = self.shared.macros.recording {
            if key == "q" {
                self.shared.macros.recording = None;
                self.close(recording);
                self.clear_input();
                return Ok(Next::Waits);
            }
            if origin != Origin::Mapping {
                self.record_key(key);
            }
        }
        if self.escape(key)? {
            return Ok(Next::Waits);
        }
        let input = self.vim.state.input.clone();
        input.borrow_mut().keys += key;
        let keys = input.borrow().keys.clone();
        let digits = keys.bytes().take_while(u8::is_ascii_digit).count();
        if digits > 0 && digits == keys.len() && !keys.starts_with('0') {
            return Ok(Next::Waits);
        }
        let context = if self.vim.state.is_visual {
            Context::Visual
        } else {
            Context::Normal
        };
        let (number, rest) = keys.split_at(digits);
        let mut main = if rest.is_empty() { number } else { rest };
        // An operator of several keys is typed twice with the last one only.
        let shortcut = input.borrow().shortcut.clone();
        if let Some(shortcut) = shortcut.as_deref().filter(|shortcut| {
            let last = shortcut.char_indices().last().map_or(0, |(at, _)| at);
            &shortcut[last..] == main
        }) {
            main = shortcut;
        }
        match self.match_command(main, context)? {
            Match::None => {
                self.clear_input();
                Ok(Next::Unknown)
            }
            Match::Partial { takes_literal } => {
                self.vim.state.takes_literal |= takes_literal;
                Ok(Next::Waits)
            }
            Match::Refused => {
                self.clear_input();
                Ok(Next::Waits)
            }
            Match::Full(command) => {
                self.vim.state.takes_literal = false;
                let mut input = input.borrow_mut();
                input.keys.clear();
                if !number.is_empty() && number != "0" {
                    input.push_repeat(number);
                }
                Ok(Next::Run(command))
            }
        }
    }

    fn match_command(&self, keys: &str, context: Context) -> Outcome<Match> {
        let mut input = self.vim.state.input.borrow_mut();
        let is_pending = input.operator.is_some();
        let context = if is_pending {
            Context::Pending
        } else {
            context
        };
        let mapped = self
            .shared
            .keymap
            .len()
            .checked_sub(self.shared.default_count);
        let from = match mapped {
            Some(mapped) if self.shared.is_plain => mapped,
            // Somebody removed a key that was there by itself.
            None if self.shared.is_plain => {
                let error = "TypeError: Cannot read properties of undefined (reading 'context')";
                return Err(Fault(error.to_owned()));
            }
            _ => 0,
        };
        let mut partial = Vec::new();
        let mut full = None;
        for command in &self.shared.keymap[from..] {
            let is_elsewhere = match command.context {
                None => context == Context::Insert,
                Some(wanted) => wanted != context,
            };
            if is_elsewhere || is_pending && matches!(command.deed, Deed::Act { .. }) {
                continue;
            }
            match fit(keys, &command.keys) {
                Some(Fit::Full) => {
                    full = Some(command.clone());
                    break;
                }
                Some(Fit::Partial) => partial.push(command),
                None => {}
            }
        }
        let Some(command) = full else {
            return Ok(match &partial[..] {
                [] => Match::None,
                all => Match::Partial {
                    takes_literal: all.len() == 1 && takes_letter(&all[0].keys),
                },
            });
        };
        if takes_any(&command.keys) {
            let Some(letter) = last_letter(keys) else {
                return Ok(Match::Refused);
            };
            input.letter = Some(letter);
        }
        Ok(Match::Full(command))
    }

    /// Presses the keys that a mapping stands for. `from` says which one it is, so that none calls itself.
    pub fn follow_keys(&mut self, keys: &str, from: Option<usize>, is_plain: bool) -> Outcome<()> {
        if from.is_some() && self.shared.following.contains(&from) {
            return Ok(());
        }
        let was_plain = self.shared.is_plain;
        self.shared.following.push(from);
        self.shared.is_plain = is_plain;
        let result = self.press_all(keys);
        self.shared.following.pop();
        self.shared.is_plain = !self.shared.following.is_empty() && was_plain;
        if self.shared.following.is_empty()
            && let Some(prompt) = self.shared.virtual_prompt.take()
        {
            self.show_prompt(prompt);
        }
        result
    }

    fn press_all(&mut self, keys: &str) -> Outcome<()> {
        let mut rest = keys;
        loop {
            let before = rest;
            let Some(key) = next_key(&mut rest) else {
                return Ok(());
            };
            let was_inserting = self.vim.state.is_inserting;
            if self.shared.virtual_prompt.is_some() {
                self.send_to_prompt(key)?;
                continue;
            }
            let is_taken = self.handle(key, Origin::Mapping)?;
            if is_taken || !was_inserting || !self.vim.state.is_inserting {
                continue;
            }
            let name = key.strip_prefix('<').and_then(|key| key.strip_suffix('>'));
            let Some(name) = name else {
                self.replace_selection(key);
                continue;
            };
            let name = name.rsplit('-').next().unwrap_or_default().to_lowercase();
            match (name.as_str(), browser_key(&name)) {
                ("lt", _) => self.replace_selection("<"),
                ("space", _) => self.replace_selection(" "),
                ("cr", _) => self.replace_selection("\n"),
                (_, Some(name)) => {
                    if let Some(key) = plain_key(name) {
                        self.press_plain(key);
                    }
                }
                _ => {
                    self.replace_selection("<");
                    rest = &before[before.find('<').unwrap_or(0) + 1..];
                }
            }
        }
    }

    pub fn process(&mut self, command: &Rc<Command>) -> Outcome<()> {
        self.vim.state.input.borrow_mut().repeat = None;
        self.process_deed(command)
    }

    pub fn process_deed(&mut self, command: &Rc<Command>) -> Outcome<()> {
        match command.deed.clone() {
            Deed::Move(motion, args) => self.process_motion(motion, args),
            Deed::Operate(operator, args) => {
                let is_long = command.keys.chars().count() > 1;
                let shortcut = is_long.then(|| command.keys.clone());
                self.process_operator(operator, args, shortcut, command.leaves_block)
            }
            Deed::OperateOver {
                operator,
                args,
                motion,
                motion_args,
                lines,
            } => {
                let was_visual = self.vim.state.is_visual;
                self.vim.state.is_line |= was_visual && lines;
                let is_long = command.keys.chars().count() > 1;
                let shortcut = is_long.then(|| command.keys.clone());
                self.process_operator(operator, args, shortcut, false)?;
                if was_visual {
                    Ok(())
                } else {
                    self.process_motion(motion, motion_args)
                }
            }
            Deed::Act { action, motion } => self.process_action(command, action, motion),
            Deed::Search { forward, query } => self.process_search(forward, query),
            Deed::Ex => {
                self.ask_command();
                Ok(())
            }
            Deed::Keys(_) | Deed::Nothing => Ok(()),
        }
    }

    pub fn process_motion(&mut self, motion: Motion, args: MotionArgs) -> Outcome<()> {
        {
            let mut input = self.vim.state.input.borrow_mut();
            input.motion = Some(motion);
            input.motion_args = Some(args);
        }
        self.eval_input()
    }

    fn process_operator(
        &mut self,
        operator: Operator,
        args: OperatorArgs,
        shortcut: Option<String>,
        leaves_block: bool,
    ) -> Outcome<()> {
        // The original goes on with the input that it had, even if it was forgotten.
        let input = self.vim.state.input.clone();
        let before = input.borrow().operator;
        if before.is_some_and(|before| is_same(before, operator)) {
            {
                let mut input = input.borrow_mut();
                input.motion = Some(Motion::OverLines);
                input.motion_args = Some(MotionArgs {
                    linewise: true,
                    repeat: 1,
                    ..MotionArgs::default()
                });
            }
            return self.eval_input();
        }
        if before.is_some() {
            self.clear_input();
        }
        {
            let mut input = input.borrow_mut();
            input.operator = Some(operator);
            input.operator_args = Some(args);
            input.over = None;
            if shortcut.is_some() {
                input.shortcut = shortcut;
            }
        }
        if leaves_block {
            self.vim.state.is_block = false;
            self.show_selection();
        }
        if self.vim.state.is_visual {
            self.eval_input()?;
        }
        Ok(())
    }

    fn process_action(
        &mut self,
        command: &Rc<Command>,
        action: Action,
        motion: Option<Motion>,
    ) -> Outcome<()> {
        let input = self.vim.state.input.clone();
        let repeat = input.borrow().typed_repeat();
        let letter = input.borrow().letter;
        if let Some(motion) = motion {
            self.process_motion(motion, MotionArgs::default())?;
            self.eval_input()?;
        }
        let register = input.borrow().register;
        self.clear_input();
        self.vim.state.last_motion = None;
        if command.is_edit {
            self.note_edit(&input, Some(command.clone()));
        }
        self.act(
            action,
            &crate::actions::ActionArgs {
                repeat: repeat.max(1),
                repeat_is_explicit: repeat > 0,
                register,
                letter,
            },
        )
    }

    /// `.` does this again.
    fn note_edit(&mut self, input: &Rc<RefCell<Input>>, action: Option<Rc<Command>>) {
        if self.shared.macros.is_playing {
            return;
        }
        let state = &mut self.vim.state;
        state.last_edit = Some(input.clone());
        state.last_action = action;
        let height = state.sel.head.line - state.sel.anchor.line;
        self.shared.macros.block_height = if state.is_block { height } else { 0 };
        self.forget_inserted();
    }

    /// Runs the motion and the operator that were typed.
    pub fn eval_input(&mut self) -> Outcome<()> {
        let input = self.vim.state.input.clone();
        let Input {
            operator,
            motion,
            register,
            letter,
            ..
        } = input.borrow().clone();
        let mut motion_args = input.borrow().motion_args.unwrap_or(MotionArgs {
            repeat: 1,
            ..MotionArgs::default()
        });
        let mut operator_args = input.borrow().operator_args.unwrap_or_default();
        let (old_head, old_anchor) = if self.vim.state.is_visual {
            let Sel { anchor, head } = self.vim.state.sel;
            (self.clip(head, None), self.clip(anchor, None))
        } else {
            (self.head(), self.anchor())
        };
        if operator.is_some() {
            self.note_edit(&input, None);
        }
        let mut repeat = {
            let input = input.borrow();
            input.repeat.unwrap_or_else(|| input.typed_repeat())
        };
        if repeat > 0 && motion_args.explicit_repeat {
            motion_args.repeat_is_explicit = true;
        } else if !motion_args.explicit_repeat && repeat == 0 {
            repeat = 1;
            motion_args.repeat_is_explicit = false;
        }
        if letter.is_some() {
            motion_args.letter = letter;
        }
        motion_args.repeat = repeat;
        self.clear_input();
        let (mut new_head, mut new_anchor) = (None, None);
        if let Some(motion) = motion {
            let moved = self.go(motion, old_head, &mut motion_args, operator.is_some());
            if input.borrow().motion_args.is_some() {
                input.borrow_mut().motion_args = Some(motion_args);
            }
            let moved = moved?;
            self.vim.state.last_motion = Some(motion);
            let Some(moved) = moved else {
                return Ok(());
            };
            if motion_args.to_jump_list {
                let from = self.shared.jumps.before_word.take().unwrap_or(old_head);
                if let Moved::To(to) = moved {
                    self.note_jump(from, to);
                }
            }
            let mut head = match moved {
                Moved::To(pos) => pos,
                Moved::Range(anchor, head) => {
                    new_anchor = Some(anchor);
                    head
                }
            };
            if self.vim.state.is_visual {
                if !(self.vim.state.is_block && is_far(head.ch)) {
                    head = self.clip(head, Some(old_head));
                }
                let anchor = new_anchor.map_or(old_anchor, |anchor| self.clip(anchor, None));
                new_anchor = Some(anchor);
                self.vim.state.sel = Sel::new(anchor, head);
                self.show_selection();
                self.mark_selection(anchor, head);
            } else if operator.is_none() {
                head = self.clip(head, Some(old_head));
                self.set_caret(head);
            }
            new_head = Some(head);
        }
        let Some(operator) = operator else {
            return Ok(());
        };
        let over = input.borrow().over;
        if let Some(over) = over {
            let (anchor, head) = (over.sel.anchor, over.sel.head);
            let lines = (head.line - anchor.line).abs();
            let letters = (head.ch - anchor.ch).abs();
            let is_long = !over.is_line && (over.is_block || lines == 0);
            let ch = old_anchor.ch + if is_long { letters } else { 0 };
            let head = Pos::new(old_anchor.line + lines, ch);
            new_anchor = Some(old_anchor);
            new_head = Some(head);
            let state = &mut self.vim.state;
            state.is_visual = true;
            state.is_line = over.is_line;
            state.is_block = over.is_block;
            state.sel = Sel::new(old_anchor, head);
            self.show_selection();
        } else if self.vim.state.is_visual {
            input.borrow_mut().over = Some(Over {
                sel: self.vim.state.sel,
                is_line: self.vim.state.is_line,
                is_block: self.vim.state.is_block,
            });
        }
        let (linewise, ranges) = if self.vim.state.is_visual {
            let sel = self.vim.state.sel;
            let linewise = self.vim.state.is_line || operator_args.linewise;
            let shape = if self.vim.state.is_block {
                Shape::Block
            } else if linewise {
                Shape::Lines
            } else {
                Shape::Letters
            };
            let end = self.whole_letters(sel.start(), sel.end());
            // The original changes what is selected along with it.
            if sel.is_backward() {
                self.vim.state.sel.anchor = end;
            } else {
                self.vim.state.sel.head = end;
            }
            let mut ranges = self.ranges(Sel::new(sel.start(), end), shape, false);
            if linewise {
                for range in &mut ranges.all {
                    range.head = if shape == Shape::Block {
                        Pos::new(range.head.line, self.line_len(range.head.line))
                    } else {
                        Pos::new(range.head.line + 1, 0)
                    };
                }
            }
            (linewise, ranges)
        } else {
            let one = new_anchor.unwrap_or(old_anchor);
            let other = new_head.unwrap_or(old_head);
            let (mut start, mut end) = (one.min(other), one.max(other));
            let linewise = motion_args.linewise || operator_args.linewise;
            if linewise {
                start.ch = 0;
                end = Pos::new(end.line + 1, 0);
            } else if motion_args.forward {
                end = self.without_breaks(start, end);
            }
            let end = self.whole_letters(start, end);
            let exclusive = !motion_args.inclusive || linewise;
            (
                linewise,
                self.ranges(Sel::new(start, end), Shape::Letters, exclusive),
            )
        };
        self.select_ranges(&ranges);
        self.vim.state.last_motion = None;
        operator_args.linewise = linewise;
        if input.borrow().operator_args.is_some() {
            input.borrow_mut().operator_args = Some(operator_args);
        }
        let to = self.run_operator(
            operator,
            &crate::operators::Work {
                args: operator_args,
                repeat,
                register,
                ranges: ranges.all,
                old_anchor,
                new_head,
            },
        )?;
        if self.vim.state.is_visual {
            self.leave_visual(to.is_some())?;
        }
        if let Some(to) = to {
            self.set_caret(to);
        }
        Ok(())
    }

    /// Leaves out the breaks and the spaces at the end of what a motion went over.
    fn without_breaks(&self, start: Pos, mut end: Pos) -> Pos {
        let text = self.range_text(start, end);
        let kept = text.trim_end_matches(crate::units::is_space_char);
        if !text[kept.len()..].contains('\n') {
            return end;
        }
        let mut lines: Vec<_> = text.split('\n').collect();
        lines.pop();
        let mut line = lines.pop();
        while let Some(blank) = line
            && !lines.is_empty()
            && !blank.is_empty()
            && crate::units::is_blank(blank)
        {
            end = Pos::new(end.line - 1, 0);
            line = lines.pop();
        }
        if line.is_some_and(|line| !line.is_empty()) {
            end.line -= 1;
            end.ch = self.line_len(end.line);
        } else {
            end.ch = 0;
        }
        end
    }
}

/// Operators that change the case count as one, whatever they make of the letters.
fn is_same(one: Operator, other: Operator) -> bool {
    use Operator::{Indent, ToLower, ToUpper, ToggleCase};
    let is_case = |operator| matches!(operator, ToLower | ToUpper | ToggleCase);
    let is_indent = |operator| matches!(operator, Indent(_));
    one == other || is_case(one) && is_case(other) || is_indent(one) && is_indent(other)
}

/// The letter that a command such as `f` gets. `None` if it is no letter.
fn last_letter(keys: &str) -> Option<char> {
    let named = keys.strip_suffix('>').and_then(|keys| {
        let start = keys.rfind('<')?;
        let name = &keys[start + 1..];
        (!name.is_empty() && !name.contains('>')).then_some(name)
    });
    match named {
        Some("CR" | "S-CR") => Some('\n'),
        Some("Space" | "S-Space") => Some(' '),
        Some(_) => None,
        None => keys.chars().last().filter(|letter| letter.len_utf16() == 1),
    }
}

pub fn plain_key(name: &str) -> Option<PlainKey> {
    Some(match name.strip_prefix("Arrow").unwrap_or(name) {
        "Left" => PlainKey::Left,
        "Right" => PlainKey::Right,
        "Up" => PlainKey::Up,
        "Down" => PlainKey::Down,
        "Backspace" => PlainKey::Backspace,
        "Delete" => PlainKey::Delete,
        _ => return None,
    })
}
