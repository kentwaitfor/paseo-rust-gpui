//! The commands after `:`.

use std::cell::RefCell;
use std::cmp::Ordering;
use std::collections::HashMap;
use std::rc::Rc;

use crate::editor::Direction;
use crate::keymap::{Command, Context, Deed, Motion, MotionArgs, OperatorArgs};
use crate::operators::Work;
use crate::pattern::{
    Pattern, Unreadable, filled, next_key, replacement, replacement_from_vim, split,
};
use crate::places::{Pos, Sel};
use crate::prompt::Asks;
use crate::registers::{Register, Taken, is_register};
use crate::search::Finder;
use crate::session::Session;
use crate::state::{Fault, Outcome, Setting, SharedChain};
use crate::units::{self, FAR, Scanner, is_latin, is_space_char};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Built {
    ColorScheme,
    Map(Option<Context>, bool),
    Unmap,
    ClearMaps(Option<Context>),
    Write,
    Undo,
    Redo,
    Set(Option<Scope>),
    Sort,
    Substitute,
    StartInsert,
    NoHighlight,
    Yank,
    DeleteMarks,
    Marks,
    Registers,
    Global,
    Delete,
    Join,
    Normal,
    Version,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Scope {
    Local,
    Global,
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum Does {
    Built(Built),
    /// Somebody mapped it to keys, or to another command.
    Keys(String),
    Command(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExCommand {
    name: String,
    does: Does,
}

pub fn ex_commands() -> HashMap<String, Rc<ExCommand>> {
    use Built::*;
    use Context::*;
    let all = [
        ("colo", "colorscheme", ColorScheme),
        ("map", "map", Map(None, false)),
        ("im", "imap", Map(Some(Insert), false)),
        ("nm", "nmap", Map(Some(Context::Normal), false)),
        ("vm", "vmap", Map(Some(Visual), false)),
        ("om", "omap", Map(Some(Pending), false)),
        ("no", "noremap", Map(None, true)),
        ("nn", "nnoremap", Map(Some(Context::Normal), true)),
        ("vn", "vnoremap", Map(Some(Visual), true)),
        ("ino", "inoremap", Map(Some(Insert), true)),
        ("ono", "onoremap", Map(Some(Pending), true)),
        ("unmap", "unmap", Unmap),
        ("mapc", "mapclear", ClearMaps(None)),
        ("nmapc", "nmapclear", ClearMaps(Some(Context::Normal))),
        ("vmapc", "vmapclear", ClearMaps(Some(Visual))),
        ("imapc", "imapclear", ClearMaps(Some(Insert))),
        ("omapc", "omapclear", ClearMaps(Some(Pending))),
        ("w", "write", Write),
        ("u", "undo", Undo),
        ("red", "redo", Redo),
        ("se", "set", Set(None)),
        ("setl", "setlocal", Set(Some(Scope::Local))),
        ("setg", "setglobal", Set(Some(Scope::Global))),
        ("sor", "sort", Sort),
        ("s", "substitute", Substitute),
        ("start", "startinsert", StartInsert),
        ("noh", "nohlsearch", NoHighlight),
        ("y", "yank", Yank),
        ("delm", "delmarks", DeleteMarks),
        ("marks", "marks", Marks),
        ("reg", "registers", Registers),
        ("v", "vglobal", Global),
        ("d", "delete", Delete),
        ("j", "join", Join),
        ("norm", "normal", Built::Normal),
        ("g", "global", Global),
        ("ve", "version", Version),
    ];
    let entry = |(short, name, built): (&str, &str, Built)| {
        let command = ExCommand {
            name: name.to_owned(),
            does: Does::Built(built),
        };
        (short.to_owned(), Rc::new(command))
    };
    all.into_iter().map(entry).collect()
}

/// A command as it was typed.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Typed {
    pub input: String,
    pub name: String,
    line: Option<i64>,
    line_end: Option<i64>,
    /// The lines that it is about if no line was typed.
    first: i64,
    last: Option<i64>,
    /// Everything after its name.
    rest: Option<String>,
}

impl Typed {
    fn args(&self) -> Vec<&str> {
        let rest = self.rest.as_deref().unwrap_or_default();
        rest.split(is_space_char)
            .filter(|arg| !arg.is_empty())
            .collect()
    }

    /// The last line, or else all of them. The first line counts as none here, as in the original.
    fn end_or(&self, last: i64) -> i64 {
        let is_known = |line: &Option<i64>| line.is_some_and(|line| line != 0);
        let known = [self.line_end, self.line].into_iter().find(is_known);
        known.flatten().unwrap_or(last)
    }
}

/// Lines that `:g` found, and what it does with each.
#[derive(Debug, Clone)]
pub struct Chain {
    lines: Vec<usize>,
    next: usize,
    command: String,
}

/// A substitution on its way.
#[derive(Debug, Clone)]
pub struct Replacing {
    finder: Finder,
    pattern: Rc<Pattern>,
    pub with: String,
    is_global: bool,
    first: i64,
    last: i64,
    /// Where the current match is.
    from: Pos,
    to: Pos,
    last_pos: Option<Pos>,
    changed_line: Option<i64>,
    joined: bool,
    is_done: bool,
    matches: usize,
    chain: Option<SharedChain>,
}

fn error(message: impl Into<String>) -> Fault {
    Fault(message.into())
}

fn undefined(name: &str) -> Fault {
    error(format!(
        "TypeError: Cannot read properties of undefined (reading '{name}')"
    ))
}

/// The number that a text starts with.
fn leading_number(text: &str) -> Option<i64> {
    let text = text.trim_start_matches(is_space_char);
    let (is_negative, digits) = match text.strip_prefix('-') {
        Some(rest) => (true, rest),
        None => (false, text.strip_prefix('+').unwrap_or(text)),
    };
    let number = Scanner::new(digits).number()?;
    Some(if is_negative { -number } else { number })
}

impl Session<'_> {
    /// Runs a command. Says how often what comes after it runs, which the original gets wrong for `:s`.
    pub fn run_command(&mut self, input: &str, chain: Option<&SharedChain>) -> Outcome<u32> {
        self.deeper(|vim| vim.operate(true, |vim| vim.run_typed(input, chain)))
    }

    fn told<T>(&mut self, result: Outcome<T>) -> Outcome<T> {
        if let Err(Fault(message)) = &result {
            self.notify(message.clone());
        }
        result
    }

    fn run_typed(&mut self, input: &str, chain: Option<&SharedChain>) -> Outcome<u32> {
        let before = self.shared.registers.get(Some(':')).text();
        self.shared
            .registers
            .get(Some(':'))
            .set(input, false, false);
        let parsed = self.parse_command(input);
        let (mut typed, rest) = self.told(parsed)?;
        if self.vim.state.is_visual {
            self.leave_visual(true)?;
        }
        if typed.name.is_empty() {
            if let Some(line) = typed.line {
                let moved = self.move_to_line(line);
                self.told(moved)?;
                return Ok(1);
            }
            self.notify(format!("Not an editor command \":{input}\""));
            return Ok(0);
        }
        let Some(command) = self.command_named(&typed.name) else {
            self.notify(format!("Not an editor command \":{input}\""));
            return Ok(0);
        };
        if matches!(command.does, Does::Built(Built::Marks | Built::Registers)) {
            self.shared
                .registers
                .get(Some(':'))
                .set(&before, false, false);
        }
        if !rest.is_empty() {
            typed.rest = Some(rest.lines().next().unwrap_or_default().to_owned());
        }
        match &command.does {
            Does::Keys(keys) => {
                self.follow_keys(keys, Some(Rc::as_ptr(&command) as usize), true)?;
                Ok(0)
            }
            Does::Command(input) => {
                self.run_command(input, None)?;
                Ok(0)
            }
            Does::Built(Built::Substitute) => {
                let result = self.substitute(&typed, chain);
                self.told(result)
            }
            Does::Built(built) => {
                let result = self.run_built(*built, &typed);
                self.told(result)?;
                Ok(1)
            }
        }
    }

    pub fn command_named(&self, name: &str) -> Option<Rc<ExCommand>> {
        let ends = name
            .char_indices()
            .map(|(at, letter)| at + letter.len_utf8());
        let ends: Vec<_> = ends.collect();
        ends.into_iter().rev().find_map(|end| {
            let command = self.shared.ex_commands.get(&name[..end])?;
            command.name.starts_with(name).then(|| command.clone())
        })
    }

    /// Reads the lines and the name of a command. What is left are its arguments.
    pub fn parse_command<'text>(&mut self, input: &'text str) -> Outcome<(Typed, &'text str)> {
        let mut scanner = Scanner::new(input);
        scanner.eat_while(|letter| letter == ':');
        let mut typed = Typed {
            input: input.to_owned(),
            ..Typed::default()
        };
        // At the end the original goes back by a letter, also if it took none.
        let mut goes_back = false;
        if scanner.eat("%") {
            typed.line = Some(0);
            typed.line_end = Some(self.last_line());
        } else {
            goes_back = scanner.is_done();
            typed.line = self.parse_line(&mut scanner)?;
            if typed.line.is_some() {
                goes_back = false;
                if scanner.eat(",") {
                    goes_back = scanner.is_done();
                    typed.line_end = self.parse_line(&mut scanner)?;
                }
            }
        }
        if let Some(line) = typed.line {
            typed.first = line;
            typed.last = typed.line_end;
        } else if self.vim.state.is_visual {
            typed.first = self.mark_pos('<').map_or(0, |pos| pos.line);
            typed.last = self.mark_pos('>').map(|pos| pos.line);
        } else {
            typed.first = self.head().line;
        }
        let mut rest = scanner.rest();
        if goes_back {
            let last = input.char_indices().last().map_or(0, |(at, _)| at);
            rest = &input[last..];
        }
        let word = rest.find(|letter| !is_latin(letter)).unwrap_or(rest.len());
        let end = if word > 0 {
            word
        } else if rest.starts_with("!!") || rest.starts_with("@@") {
            2
        } else if rest.starts_with(|letter| "!#&*<=>@~".contains(letter)) {
            1
        } else {
            rest.find('\n').unwrap_or(rest.len())
        };
        rest[..end].clone_into(&mut typed.name);
        Ok((typed, &rest[end..]))
    }

    fn parse_line(&mut self, scanner: &mut Scanner<'_>) -> Outcome<Option<i64>> {
        if let Some(line) = scanner.number() {
            return Ok(Some(line - 1));
        }
        let line = match scanner.peek() {
            Some('.') => {
                scanner.next();
                self.head().line
            }
            Some('$') => {
                scanner.next();
                self.last_line()
            }
            Some('\'') => {
                scanner.next();
                let pos = scanner.next().and_then(|name| self.mark_pos(name));
                pos.ok_or_else(|| error("Error: Mark not set"))?.line
            }
            Some('-' | '+') => self.head().line,
            _ => return Ok(None),
        };
        let mut ahead = scanner.clone();
        let is_back = ahead.eat("-");
        if !is_back {
            ahead.eat("+");
        }
        Ok(Some(match ahead.number() {
            Some(offset) => {
                *scanner = ahead;
                line + if is_back { -offset } else { offset }
            }
            None => line,
        }))
    }

    fn move_to_line(&mut self, line: i64) -> Outcome<()> {
        self.vim.state.input.borrow_mut().repeat = Some(line + 1);
        let args = MotionArgs {
            explicit_repeat: true,
            linewise: true,
            ..MotionArgs::default()
        };
        self.process_motion(Motion::ToLineOrEdge, args)
    }

    fn run_built(&mut self, built: Built, typed: &Typed) -> Outcome<()> {
        match built {
            Built::ColorScheme => {
                if typed.args().is_empty() {
                    self.notify(String::new());
                }
            }
            Built::Map(context, is_plain) => return self.map(typed, context, is_plain),
            Built::Unmap => return self.unmap(typed),
            Built::ClearMaps(context) => self.clear_maps(context),
            // Paseo has no command for saving that this could call.
            Built::Write | Built::Substitute => {}
            Built::Undo => self.walk_history(Direction::Back),
            Built::Redo => self.walk_history(Direction::Ahead),
            Built::Set(scope) => return self.set_option(typed, scope),
            Built::Sort => return self.sort(typed),
            Built::StartInsert => {
                let is_end = typed.rest.as_deref() == Some("!");
                return self.follow_keys(if is_end { "A" } else { "i" }, None, true);
            }
            Built::NoHighlight => self.clear_highlight(),
            Built::Yank => {
                let text = self.line_string(self.head().line);
                self.keep(Some('0'), Taken::Copied, &text, true, true);
            }
            Built::DeleteMarks => self.delete_marks(typed),
            Built::Marks => self.show_marks(typed),
            Built::Registers => self.show_registers(typed),
            Built::Global => return self.global(typed),
            Built::Delete => return self.delete_lines(typed),
            Built::Join => {
                self.set_caret(Pos::new(typed.first, 0));
                let last = typed.last.unwrap_or(typed.first);
                return self.join_lines(last - typed.first, false);
            }
            Built::Normal => return self.normal(typed),
            Built::Version => self.notify("Codemirror-vim version: 6.3.0".to_owned()),
        }
        Ok(())
    }

    // Mappings.

    fn map(&mut self, typed: &Typed, context: Option<Context>, is_plain: bool) -> Outcome<()> {
        let args = typed.args();
        let [from, to, ..] = args[..] else {
            self.notify(format!("Invalid mapping: {}", typed.input));
            return Ok(());
        };
        if let Some(name) = from.strip_prefix(':').filter(|name| !name.is_empty()) {
            if context.is_some() {
                return Err(error("Error: Mode not supported for ex mappings"));
            }
            let does = match to.strip_prefix(':').filter(|command| !command.is_empty()) {
                Some(command) => Does::Command(command.to_owned()),
                None => Does::Keys(to.to_owned()),
            };
            let command = ExCommand {
                name: name.to_owned(),
                does,
            };
            self.shared
                .ex_commands
                .insert(name.to_owned(), Rc::new(command));
            return Ok(());
        }
        self.add_mapping(Command {
            context,
            is_plain,
            ..Command::new(from, Deed::Keys(to.to_owned()))
        });
        Ok(())
    }

    fn add_mapping(&mut self, command: Command) {
        let mut rest = command.keys.as_str();
        while let Some(key) = next_key(&mut rest) {
            self.shared.langmap.use_key(key);
        }
        self.shared.keymap.insert(0, Rc::new(command));
    }

    fn unmap(&mut self, typed: &Typed) -> Outcome<()> {
        let args = typed.args();
        let is_gone = args.first().is_some_and(|from| {
            if let Some(name) = from.strip_prefix(':').filter(|name| !name.is_empty()) {
                let commands = &mut self.shared.ex_commands;
                let is_built = |command: &Rc<ExCommand>| matches!(command.does, Does::Built(_));
                return commands.get(name).is_some_and(|command| !is_built(command))
                    && commands.remove(name).is_some();
            }
            let keymap = &mut self.shared.keymap;
            let is_meant =
                |command: &Rc<Command>| command.keys == *from && command.context.is_none();
            let Some(at) = keymap.iter().position(is_meant) else {
                return false;
            };
            keymap.remove(at);
            let mut rest = *from;
            while let Some(key) = next_key(&mut rest) {
                self.shared.langmap.free_key(key);
            }
            true
        });
        if !is_gone {
            self.notify(format!("No such mapping: {}", typed.input));
        }
        Ok(())
    }

    fn clear_maps(&mut self, context: Option<Context>) {
        let (len, default_count) = (self.shared.keymap.len(), self.shared.default_count);
        // If keys were removed that were there by themselves, the original keeps the wrong end of the list.
        let mapped = match len.checked_sub(default_count) {
            Some(mapped) => mapped,
            None => len.saturating_sub(default_count - len),
        };
        let kept = self.shared.keymap.split_off(mapped);
        let mapped = std::mem::replace(&mut self.shared.keymap, kept);
        let Some(context) = context else { return };
        for command in mapped.into_iter().rev() {
            if command.context.is_some() {
                if command.context != Some(context) {
                    self.add_mapping((*command).clone());
                }
                continue;
            }
            for other in [Context::Normal, Context::Insert, Context::Visual] {
                if other != context {
                    self.add_mapping((*command).clone().within(other));
                }
            }
        }
    }

    // Options.

    fn set_option(&mut self, typed: &Typed, scope: Option<Scope>) -> Outcome<()> {
        let args = typed.args();
        let Some(arg) = args.first() else {
            self.notify(format!("Invalid mapping: {}", typed.input));
            return Ok(());
        };
        let (mut name, value) = match arg.split_once('=') {
            Some((name, value)) => (name, Some(value)),
            None => (*arg, None),
        };
        let (mut asks, mut toggles) = (false, false);
        if let Some(asked) = name.strip_suffix('?') {
            if value.is_some_and(|value| !value.is_empty()) {
                let rest = typed.rest.as_deref().unwrap_or_default();
                return Err(error(format!("Error: Trailing characters: {rest}")));
            }
            name = asked;
            asks = true;
        } else if let Some(toggled) = name.strip_suffix('!') {
            name = toggled;
            toggles = true;
        }
        let mut value = value.map(|value| Setting::Text(value.to_owned()));
        if value.is_none()
            && let Some(switched_off) = name.strip_prefix("no")
        {
            name = switched_off;
            value = Some(Setting::Bool(false));
        }
        let is_switch = name == "pcre";
        if is_switch {
            if toggles {
                let is_on = self.option(name, scope) == Ok(Some(Setting::Bool(true)));
                value = Some(Setting::Bool(!is_on));
            } else if value.is_none() {
                value = Some(Setting::Bool(true));
            }
        }
        match value {
            Some(value) if !asks => {
                if let Err(message) = self.change_option(name, value, scope) {
                    self.notify(message);
                }
            }
            _ => {
                let message = match self.option(name, scope) {
                    Err(message) => message,
                    Ok(Some(Setting::Bool(true))) => format!(" {name}"),
                    Ok(Some(Setting::Bool(false))) => format!(" no{name}"),
                    Ok(Some(Setting::Text(value))) => format!("  {name}={value}"),
                    Ok(None) => format!("  {name}=undefined"),
                };
                self.notify(message);
            }
        }
        Ok(())
    }

    fn option(&self, name: &str, scope: Option<Scope>) -> Result<Option<Setting>, String> {
        let text = |value: Option<String>| Ok(value.map(Setting::Text));
        match name {
            "filetype" | "ft" => text(None),
            "textwidth" | "tw" if scope == Some(Scope::Global) => text(None),
            "textwidth" | "tw" => text(self.vim.text_width.map(|width| width.to_string())),
            "langmap" | "lmap" => text(Some(self.shared.langmap.text.clone())),
            "pcre" | "insertModeEscKeysTimeout" => {
                let local = self.vim.state.options.get(name);
                let local = local.filter(|_| scope != Some(Scope::Global));
                let global = self.shared.options.get(name);
                let global = global.filter(|_| scope != Some(Scope::Local));
                Ok(local.or(global).cloned())
            }
            _ => Err(format!("Unknown option: {name}")),
        }
    }

    fn change_option(
        &mut self,
        name: &str,
        value: Setting,
        scope: Option<Scope>,
    ) -> Result<(), String> {
        let is_local = scope != Some(Scope::Global);
        let written = match &value {
            Setting::Bool(_) => String::new(),
            Setting::Text(text) => text.clone(),
        };
        match name {
            "filetype" | "ft" => {}
            "textwidth" | "tw" => {
                let width = written.trim().parse::<f64>().unwrap_or_default();
                let width = (width + 0.5).floor() as i64;
                if is_local && width > 1 {
                    self.vim.text_width = Some(width);
                }
            }
            "langmap" | "lmap" => self.shared.langmap.set(&written),
            "pcre" | "insertModeEscKeysTimeout" => {
                let value = match (name, value) {
                    ("pcre", Setting::Text(text)) if !text.is_empty() => {
                        return Err(format!("Invalid argument: pcre={text}"));
                    }
                    ("pcre", Setting::Text(_)) => Setting::Bool(true),
                    (_, value) => value,
                };
                if scope != Some(Scope::Local) {
                    self.shared.options.insert(name.to_owned(), value.clone());
                }
                if is_local {
                    self.vim.state.options.insert(name.to_owned(), value);
                }
            }
            _ => return Err(format!("Unknown option: {name}")),
        }
        Ok(())
    }

    // Lists.

    fn show_registers(&mut self, typed: &Typed) {
        let registers = &self.shared.registers.all;
        let mut list = "----------Registers----------\n\n".to_owned();
        let args = typed.args();
        if args.is_empty() {
            for (name, register) in registers.iter() {
                let text = register.text();
                if !text.is_empty() {
                    list += &format!("\"{name}    {text}\n");
                }
            }
        }
        for name in args.concat().chars().filter(|name| is_register(*name)) {
            let text = registers.get(name).map(Register::text).unwrap_or_default();
            list += &format!("\"{name}    {text}\n");
        }
        self.notify_for(list, true);
    }

    fn show_marks(&mut self, typed: &Typed) {
        let marks = &self.vim.state.marks;
        let mut list = "-----------Marks-----------\nmark\tline\tcol\n\n".to_owned();
        let args = typed.args();
        let names: Vec<_> = if args.is_empty() {
            marks.iter().map(|(name, _)| name).collect()
        } else {
            args.concat().chars().collect()
        };
        for name in names {
            if let Some(Pos { line, ch }) = marks.get(name).and_then(|mark| mark.find()) {
                list += &format!("{name}\t{line}\t{ch}\n");
            }
        }
        self.notify_for(list, true);
    }

    fn delete_marks(&mut self, typed: &Typed) {
        let rest = typed.rest.clone().unwrap_or_default();
        let marks = rest.trim_matches(is_space_char);
        if marks.is_empty() {
            self.notify("Argument required".to_owned());
            return;
        }
        let mut scanner = Scanner::new(marks);
        while !scanner.is_done() {
            scanner.eat_while(is_space_char);
            // The original counts in the text without its spaces, but shows the one with them.
            let shown = rest.get(scanner.at()..).unwrap_or_default().to_owned();
            let is_name = |name: Option<char>| name.filter(char::is_ascii_alphabetic);
            let Some(first) = is_name(scanner.peek()) else {
                self.notify(format!("Invalid argument: {shown}"));
                return;
            };
            scanner.next();
            if !scanner.eat("-") {
                self.vim.state.marks.remove(first);
                continue;
            }
            let Some(last) = is_name(scanner.next()) else {
                self.notify(format!("Invalid argument: {shown}"));
                return;
            };
            if first.is_ascii_lowercase() != last.is_ascii_lowercase() {
                self.notify(format!("Invalid argument: {first}-"));
                return;
            }
            if first >= last {
                self.notify(format!("Invalid argument: {shown}"));
                return;
            }
            for name in first..=last {
                self.vim.state.marks.remove(name);
            }
        }
    }

    // Lines.

    /// The original cannot change a part of the text that ends before it starts.
    fn check_order(&self, from: Pos, to: Pos) -> Outcome<()> {
        let count = |at: usize| units::count(&self.editor.text()[..at]);
        let (from, to) = (self.index(from), self.index(to));
        if from <= to {
            return Ok(());
        }
        let len = count(self.editor.text().len());
        let (from, to) = (count(from), count(to));
        Err(error(format!(
            "RangeError: Invalid change range {from} to {to} (in doc of length {len})"
        )))
    }

    fn delete_lines(&mut self, typed: &Typed) -> Outcome<()> {
        let last = typed.last.unwrap_or(typed.first);
        let (from, to) = (Pos::new(typed.first, 0), Pos::new(last + 1, 0));
        self.check_order(from, to)?;
        self.delete(&Work {
            args: OperatorArgs {
                linewise: true,
                ..OperatorArgs::default()
            },
            repeat: 1,
            register: None,
            ranges: vec![Sel::new(from, to)],
            old_anchor: from,
            new_head: None,
        });
        Ok(())
    }

    fn normal(&mut self, typed: &Typed) -> Outcome<()> {
        let Some(rest) = &typed.rest else {
            return Err(undefined("trimStart"));
        };
        let is_plain = rest.starts_with('!');
        let keys = rest.strip_prefix('!').unwrap_or(rest);
        if units::is_blank(keys) {
            self.notify("Argument is required.".to_owned());
            return Ok(());
        }
        // The original presses the `!` too.
        let keys = rest.trim_start_matches(is_space_char).to_owned();
        let lines = typed.line.map(|line| line..=typed.line_end.unwrap_or(line));
        let press = |vim: &mut Self| {
            vim.follow_keys(&keys, None, is_plain)?;
            if vim.vim.state.is_inserting {
                vim.leave_insert(true)?;
            }
            Ok(())
        };
        let Some(lines) = lines else {
            return press(self);
        };
        for line in lines {
            self.set_caret(Pos::new(line, 0));
            press(self)?;
        }
        Ok(())
    }

    fn sort(&mut self, typed: &Typed) -> Outcome<()> {
        let rest = typed.rest.clone().unwrap_or_default();
        let Some(sorting) = Sorting::read(&rest)? else {
            self.notify(format!("Invalid arguments: {rest}"));
            return Ok(());
        };
        let first = typed.line.unwrap_or(0);
        let last = typed.end_or(self.last_line());
        if first == last {
            return Ok(());
        }
        let (from, to) = (Pos::new(first, 0), Pos::new(last, self.line_len(last)));
        let text = self.range_text(from, to);
        let sorted = sorting.sort(text.split('\n').collect());
        self.check_order(from, to)?;
        self.replace(&sorted.join("\n"), from, to);
        Ok(())
    }

    // `:g` and `:s`.

    fn global(&mut self, typed: &Typed) -> Outcome<()> {
        let Some(rest) = typed.rest.as_deref() else {
            self.notify("Regular Expression missing from global".to_owned());
            return Ok(());
        };
        let excludes = typed.name.starts_with('g') && rest.starts_with('!');
        let is_inverted = typed.name.starts_with('v') || excludes;
        let rest = if excludes { &rest[1..] } else { rest };
        let tokens = split(rest, '/').unwrap_or_default();
        let (source, command) = match &tokens[..] {
            [] => (rest, String::new()),
            [source, command @ ..] => (*source, command.join("/")),
        };
        if !source.is_empty() && self.set_query(source, true, true).is_err() {
            self.notify(format!("Invalid regex: {source}"));
            return Ok(());
        }
        self.vim.state.has_searched = true;
        let query = self.shared.query.clone();
        let mut found = Vec::new();
        for line in typed.line.unwrap_or(0)..=typed.end_or(self.last_line()) {
            let Some(query) = &query else {
                return Err(undefined("test"));
            };
            if query.is_in(&self.line_string(line)) != is_inverted {
                found.push(line);
            }
        }
        if command.is_empty() {
            let lines: Vec<_> = found.iter().map(|line| self.line_string(*line)).collect();
            self.notify(lines.join("\n"));
            return Ok(());
        }
        let chain = Chain {
            lines: found
                .into_iter()
                .map(|line| self.line_handle(line))
                .collect(),
            next: 0,
            command,
        };
        self.run_chain(&Rc::new(RefCell::new(chain)), 1)
    }

    /// Goes on with the lines of `:g`. A command that fails stops it, except where the original goes on twice.
    fn run_chain(&mut self, chain: &SharedChain, mut calls: u32) -> Outcome<()> {
        while calls > 0 {
            calls -= 1;
            let (handle, command) = {
                let mut chain = chain.borrow_mut();
                let handle = chain.lines.get(chain.next).copied();
                chain.next += 1;
                (handle, chain.command.clone())
            };
            let Some(handle) = handle else {
                self.vim.line_changes = None;
                continue;
            };
            calls += match self.handled_line(handle) {
                Some(line) => self.run_command(&format!("{}{command}", line + 1), Some(chain))?,
                None => 1,
            };
        }
        Ok(())
    }

    fn substitute(&mut self, typed: &Typed, chain: Option<&SharedChain>) -> Outcome<u32> {
        let rest = typed.rest.clone().unwrap_or_default();
        let separator = rest.chars().next().unwrap_or('/');
        let tokens = split(&rest, separator).unwrap_or_default();
        let reads_javascript = self.shared.reads_javascript();
        let mut source = tokens.first().copied().unwrap_or_default().to_owned();
        if reads_javascript && !source.is_empty() {
            let pattern = Pattern::for_lines(&source, false);
            source = pattern
                .map_err(|Unreadable(message)| Fault(message))?
                .source()
                .to_owned();
        }
        if let Some(with) = tokens.get(1) {
            self.shared.replacement = Some(if reads_javascript {
                replacement(with)
            } else {
                replacement_from_vim(with)
            });
        }
        let mut trailing = tokens.get(2).copied().unwrap_or_default().split(' ');
        let flags = trailing.next().unwrap_or_default();
        let count = trailing
            .next()
            .and_then(leading_number)
            .filter(|count| *count != 0);
        if !flags.is_empty() {
            if !reads_javascript {
                source = source.replace('/', "\\/");
            }
            source = format!("{source}/{flags}");
        }
        if !source.is_empty() && self.set_query(&source, true, true).is_err() {
            self.notify(format!("Invalid regex: {source}"));
            return Ok(0);
        }
        let Some(with) = self.shared.replacement.clone() else {
            self.notify("No previous substitute regular expression".to_owned());
            return Ok(0);
        };
        let mut first = typed.line.unwrap_or_else(|| self.head().line);
        let mut last = typed.line_end.filter(|line| *line != 0).unwrap_or(first);
        if first == 0 && last == self.last_line() {
            last = FAR;
        }
        if let Some(count) = count {
            first = last;
            last = first + count - 1;
        }
        self.vim.state.has_searched = true;
        let Some(pattern) = self.shared.query.clone() else {
            return Err(undefined("source"));
        };
        let start = self.index(self.clip(Pos::new(first, 0), None));
        let mut replacing = Replacing {
            finder: Finder::new(&pattern, start)?,
            pattern,
            with,
            is_global: flags.contains('g'),
            first,
            last,
            from: Pos::default(),
            to: Pos::default(),
            last_pos: None,
            changed_line: None,
            joined: false,
            is_done: false,
            matches: 0,
            chain: chain.cloned(),
        };
        self.find_next_match(&mut replacing);
        if replacing.is_done {
            let hint = if reads_javascript {
                " (set nopcre to use vim regexps)"
            } else {
                ""
            };
            self.notify(format!("No matches for {}{hint}", replacing.pattern));
            return Ok(0);
        }
        if flags.contains('c') {
            self.ask(Asks::Replace(Box::new(replacing)), "");
            return Ok(0);
        }
        self.replace_matches(&mut replacing);
        if chain.is_none() {
            self.tell_matches(&replacing);
        }
        Ok(2)
    }

    fn find_next_match(&mut self, replacing: &mut Replacing) {
        loop {
            let text = self.editor.text();
            let before = replacing.last_pos.map(|_| replacing.to);
            let mut found = replacing.finder.find(text, false);
            let is_empty_there = found
                .as_ref()
                .is_some_and(|range| range.is_empty() && Some(self.pos(range.start)) == before);
            if is_empty_there {
                found = replacing.finder.find(text, false);
            }
            let Some(range) = found else { break };
            replacing.matches += 1;
            replacing.from = self.pos(range.start);
            replacing.to = self.pos(range.end);
            let line = replacing.from.line;
            if !(replacing.first..=replacing.last).contains(&line) {
                break;
            }
            let was_changed = replacing.changed_line == Some(line) && !replacing.joined;
            if was_changed && !replacing.is_global {
                continue;
            }
            self.editor.reveal(Some(range.start));
            self.select_one(Sel::new(replacing.from, replacing.to));
            replacing.last_pos = Some(replacing.from);
            replacing.is_done = false;
            return;
        }
        replacing.is_done = true;
    }

    fn replace_match(&mut self, replacing: &mut Replacing) {
        let Some(found) = &replacing.finder.last else {
            return;
        };
        let text = filled(&replacing.with, &found.groups);
        let range = found.range.clone();
        let line = replacing.to.line;
        self.replace_places(&text, range.start, range.end);
        let whole = self.editor.text();
        let end = whole.floor_char_boundary(range.start + text.len());
        replacing.finder.replaced(end - range.start);
        replacing.to = self.pos(end);
        replacing.changed_line = Some(replacing.to.line);
        replacing.last += replacing.to.line - line;
        replacing.joined = replacing.to.line < line;
    }

    fn replace_matches(&mut self, replacing: &mut Replacing) {
        self.operate(false, |vim| {
            while !replacing.is_done {
                vim.replace_match(replacing);
                vim.find_next_match(replacing);
            }
            vim.leave_match(replacing);
        });
    }

    fn leave_match(&mut self, replacing: &Replacing) {
        self.vim.wants_focus = true;
        if let Some(pos) = replacing.last_pos {
            self.set_caret(pos);
            self.vim.state.wanted_ch = pos.ch;
            self.vim.state.wanted_left = pos.ch as f64;
        }
    }

    fn tell_matches(&mut self, replacing: &Replacing) {
        let found = if replacing.matches > 0 {
            format!("Found {} matches", replacing.matches)
        } else {
            "No matches found".to_owned()
        };
        let hint = if self.shared.reads_javascript() {
            " (set nopcre to use Vim regexps)"
        } else {
            ""
        };
        self.notify(format!("{found} for pattern: {}{hint}", replacing.pattern));
    }

    fn stop_replacing(&mut self, replacing: &Replacing, id: u64) -> Outcome<()> {
        self.close(id);
        self.leave_match(replacing);
        if let Some(chain) = &replacing.chain {
            return self.run_chain(chain, 1);
        }
        if replacing.is_done {
            self.tell_matches(replacing);
        }
        Ok(())
    }

    /// Goes on with a substitution that asks about every match.
    pub fn answer_replacing(
        &mut self,
        replacing: &mut Replacing,
        key: &str,
        id: u64,
    ) -> Outcome<()> {
        match key {
            "y" => {
                self.replace_match(replacing);
                self.find_next_match(replacing);
            }
            "n" => self.find_next_match(replacing),
            "a" => {
                self.replace_matches(replacing);
                self.tell_matches(replacing);
            }
            "l" => {
                self.replace_match(replacing);
                self.stop_replacing(replacing, id)?;
            }
            "q" | "<Esc>" | "<C-c>" | "<C-[>" => self.stop_replacing(replacing, id)?,
            _ => {}
        }
        if replacing.is_done {
            self.stop_replacing(replacing, id)?;
        }
        Ok(())
    }
}

/// What `:sort` looks at.
#[derive(Debug, Default)]
struct Sorting {
    is_reversed: bool,
    ignores_case: bool,
    is_unique: bool,
    /// Numbers of this base are compared as numbers.
    base: Option<u32>,
    pattern: Option<Pattern>,
}

impl Sorting {
    /// `None` if it does not make sense.
    fn read(args: &str) -> Outcome<Option<Self>> {
        let mut sorting = Self::default();
        let mut scanner = Scanner::new(args);
        sorting.is_reversed = scanner.eat("!");
        if scanner.is_done() {
            return Ok(Some(sorting));
        }
        if scanner.eat_while(is_space_char).is_empty() {
            return Ok(None);
        }
        let options = scanner.eat_while(|letter| "dinuox".contains(letter));
        scanner.eat_while(is_space_char);
        let rest = scanner.rest();
        let end = rest
            .rfind('/')
            .filter(|end| rest.starts_with('/') && *end > 1);
        let (source, after) = end.map_or(("", rest), |end| (&rest[1..end], &rest[end + 1..]));
        if !units::is_blank(after) {
            return Ok(None);
        }
        sorting.ignores_case = options.contains('i');
        sorting.is_unique = options.contains('u');
        let bases = [("dn", 10), ("x", 16), ("o", 8)];
        let mut bases = bases
            .into_iter()
            .filter(|(names, _)| options.contains(|name| names.contains(name)));
        sorting.base = bases.next().map(|(_, base)| base);
        if bases.next().is_some() {
            return Ok(None);
        }
        if !source.is_empty() {
            let pattern = Pattern::for_lines(source, sorting.ignores_case);
            sorting.pattern = Some(pattern.map_err(|Unreadable(message)| Fault(message))?);
        }
        Ok(Some(sorting))
    }

    fn number(&self, line: &str) -> Option<f64> {
        let base = self.base?;
        let start = line.find(|letter: char| letter.is_digit(base))?;
        let is_negative = base != 8 && line[..start].ends_with('-');
        let digits = &line[start..];
        let hex = (base == 16)
            .then(|| {
                digits
                    .get(..2)
                    .filter(|prefix| prefix.eq_ignore_ascii_case("0x"))
            })
            .flatten()
            .map(|_| &digits[2..])
            .filter(|digits| digits.starts_with(|letter: char| letter.is_ascii_hexdigit()));
        let digits = hex
            .unwrap_or(digits)
            .chars()
            .map_while(|digit| digit.to_digit(base));
        let value = digits.fold(0.0, |value, digit| {
            value * f64::from(base) + f64::from(digit)
        });
        Some(if is_negative { -value } else { value })
    }

    fn compare(&self, one: &str, other: &str) -> Ordering {
        let units = |line: &str| {
            let lower = self.ignores_case.then(|| line.to_lowercase());
            lower
                .as_deref()
                .unwrap_or(line)
                .encode_utf16()
                .collect::<Vec<_>>()
        };
        let order = units(one).cmp(&units(other));
        if self.is_reversed {
            order.reverse()
        } else {
            order
        }
    }

    fn sort(&self, lines: Vec<&str>) -> Vec<String> {
        let mut others = Vec::new();
        let mut sorted: Vec<String>;
        if let Some(pattern) = &self.pattern {
            let mut found = Vec::new();
            for line in lines {
                let part = pattern.first_in(line).filter(|part| !part.is_empty());
                match part {
                    Some(part) => found.push((part, line.to_owned())),
                    // The original loses lines that have a number but not what is looked for.
                    None if self.number(line).is_some() => {
                        let first = line.chars().next().map(String::from);
                        found.push((first.unwrap_or_default(), String::new()));
                    }
                    None => others.push(line.to_owned()),
                }
            }
            found.sort_by(|(one, _), (other, _)| self.compare(one, other));
            sorted = found.into_iter().map(|(_, line)| line).collect();
        } else if self.base.is_some() {
            let mut found = Vec::new();
            for line in lines {
                match self.number(line) {
                    Some(number) => found.push((number, line.to_owned())),
                    None => others.push(line.to_owned()),
                }
            }
            found.sort_by(|(one, _), (other, _)| {
                let order = one.total_cmp(other);
                if self.is_reversed {
                    order.reverse()
                } else {
                    order
                }
            });
            sorted = found.into_iter().map(|(_, line)| line).collect();
        } else {
            sorted = lines.into_iter().map(str::to_owned).collect();
            sorted.sort_by(|one, other| self.compare(one, other));
        }
        let mut all = if self.is_reversed {
            sorted.append(&mut others);
            sorted
        } else {
            others.append(&mut sorted);
            others
        };
        if self.is_unique {
            all.dedup();
        }
        all
    }
}
