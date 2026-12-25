//! What the keys remember: some of it in all editors, some of it in one.

use std::cell::RefCell;
use std::collections::{HashMap, VecDeque};
use std::rc::Rc;
use std::time::Duration;

use crate::ex::{Chain, ExCommand, ex_commands};
use crate::jumps::Jumps;
use crate::keymap::{Command, Motion, MotionArgs, Operator, OperatorArgs, Shape, defaults};
use crate::keys::Langmap;
use crate::pattern::Pattern;
use crate::places::{Mark, Sel};
use crate::prompt::{Dialog, Prompt};
use crate::registers::{History, Inserted, Named, Registers};

/// Something that the original cannot do either. It forgets what was going on then.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Fault(pub String);

pub type Outcome<T> = Result<T, Fault>;

/// The value of an option, as it was written.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Setting {
    Bool(bool),
    Text(String),
}

/// The last letter that was looked for within a line.
#[derive(Debug, Clone, Copy, Default)]
pub struct LetterSearch {
    pub offset: i64,
    pub forward: bool,
    pub letter: Option<char>,
}

#[derive(Debug, Default)]
pub struct Macros {
    pub latest: Option<char>,
    pub is_playing: bool,
    /// Counts the recordings.
    pub recording: Option<u64>,
    pub queries: VecDeque<String>,
    pub inserted: Inserted,
    /// The caret moved without a change, so what is typed next begins a new list.
    pub starts_anew: bool,
    /// How many more lines of a block get what was inserted.
    pub block_height: i64,
}

/// What all editors have in common.
#[derive(Debug)]
pub struct Shared {
    /// What people mapped comes before what is there by itself.
    pub keymap: Vec<Rc<Command>>,
    pub default_count: usize,
    pub ex_commands: HashMap<String, Rc<ExCommand>>,
    pub langmap: Langmap,
    pub options: HashMap<String, Setting>,
    pub query: Option<Rc<Pattern>>,
    pub is_reversed: bool,
    pub replacement: Option<String>,
    pub jumps: Jumps,
    pub letter_search: LetterSearch,
    pub macros: Macros,
    pub registers: Registers,
    pub searched: History,
    pub commanded: History,
    /// Which mappings are followed at the moment.
    pub following: Vec<Option<usize>>,
    pub is_plain: bool,
    /// The prompt that a mapping writes into.
    pub virtual_prompt: Option<Prompt>,
    /// When matches are shown, and in which editor.
    pub highlight: Option<(Duration, u64, Rc<Pattern>)>,
    /// When the start of a mapping is given up, and in which editor.
    pub escape: Option<(Duration, u64)>,
    pub last_id: u64,
    pub is_mac: bool,
}

impl Shared {
    /// On a Mac letters can be typed with the option key.
    pub fn new(is_mac: bool) -> Self {
        let keymap = defaults();
        let options = [
            ("pcre", Setting::Bool(true)),
            ("insertModeEscKeysTimeout", Setting::Text("200".to_owned())),
        ];
        Self {
            default_count: keymap.len(),
            keymap,
            ex_commands: ex_commands(),
            langmap: Langmap::default(),
            options: options.map(|(name, value)| (name.to_owned(), value)).into(),
            query: None,
            is_reversed: false,
            replacement: None,
            jumps: Jumps::default(),
            letter_search: LetterSearch {
                forward: true,
                ..LetterSearch::default()
            },
            macros: Macros::default(),
            registers: Registers::default(),
            searched: History::default(),
            commanded: History::default(),
            following: Vec::new(),
            is_plain: false,
            virtual_prompt: None,
            highlight: None,
            escape: None,
            last_id: 0,
            is_mac,
        }
    }

    /// What is in the registers that have something in them.
    pub fn registers(&self) -> std::collections::BTreeMap<String, String> {
        let texts = self.registers.all.iter();
        let texts = texts.map(|(name, register)| (name.to_string(), register.text()));
        texts.filter(|(_, text)| !text.is_empty()).collect()
    }

    pub fn next_id(&mut self) -> u64 {
        self.last_id += 1;
        self.last_id
    }

    /// Expressions are those of JavaScript, not those of Vim.
    pub fn reads_javascript(&self) -> bool {
        self.options.get("pcre") == Some(&Setting::Bool(true))
    }
}

/// What a mapping of the insert mode takes back once it is complete.
#[derive(Debug, Clone, Default)]
pub struct Queue {
    pub inserted: String,
    pub removed: String,
}

/// What was typed of a command so far.
#[derive(Debug, Clone, Default)]
pub struct Input {
    pub prefix_repeat: String,
    pub motion_repeat: String,
    pub operator: Option<Operator>,
    pub operator_args: Option<OperatorArgs>,
    /// What was selected when the operator ran.
    pub over: Option<Over>,
    pub motion: Option<Motion>,
    pub motion_args: Option<MotionArgs>,
    pub keys: String,
    pub register: Option<char>,
    pub queue: Option<Queue>,
    pub letter: Option<char>,
    pub repeat: Option<i64>,
    pub shortcut: Option<String>,
}

impl Input {
    pub fn push_repeat(&mut self, digits: &str) {
        let repeat = match self.operator {
            None => &mut self.prefix_repeat,
            Some(_) => &mut self.motion_repeat,
        };
        *repeat += digits;
    }

    /// Zero if no number was typed.
    pub fn typed_repeat(&self) -> i64 {
        let typed = [&self.prefix_repeat, &self.motion_repeat];
        let typed = typed.into_iter().filter(|digits| !digits.is_empty());
        let product = |all: Option<i64>, digits: &String| {
            let number = crate::units::number(digits);
            Some(all.map_or(number, |all| {
                all.saturating_mul(number).min(crate::units::FAR / 4)
            }))
        };
        typed.fold(None, product).unwrap_or(0)
    }
}

/// What an operator ran over.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Over {
    pub sel: Sel,
    /// The original can have both, if lines were deleted from a block.
    pub is_line: bool,
    pub is_block: bool,
}

#[derive(Debug, Clone)]
pub struct LastSelection {
    pub anchor: Mark,
    pub head: Mark,
    pub is_line: bool,
    pub is_block: bool,
}

/// What one editor remembers until something goes wrong.
#[derive(Debug, Default)]
pub struct State {
    pub input: Rc<RefCell<Input>>,
    pub last_edit: Option<Rc<RefCell<Input>>>,
    pub last_action: Option<Rc<Command>>,
    /// Where in a line the caret wants to be.
    pub wanted_ch: i64,
    pub wanted_left: f64,
    pub last_motion: Option<Motion>,
    pub marks: Named<Mark>,
    pub is_inserting: bool,
    pub returns_to_insert: bool,
    pub insert_repeat: Option<i64>,
    pub is_visual: bool,
    pub is_line: bool,
    pub is_block: bool,
    pub last_selection: Option<LastSelection>,
    pub last_pasted: Option<String>,
    pub sel: Sel,
    pub options: HashMap<String, Setting>,
    pub takes_literal: bool,
    /// The keys of a command that is not complete.
    pub status: String,
    pub insert_end: Option<Mark>,
    pub overlay: Option<Rc<Pattern>>,
    /// Something was looked for since the last fault.
    pub has_searched: bool,
}

impl State {
    pub fn new() -> Self {
        Self {
            wanted_ch: -1,
            wanted_left: -1.0,
            ..Self::default()
        }
    }

    pub fn shape(&self) -> Shape {
        if self.is_line {
            Shape::Lines
        } else if self.is_block {
            Shape::Block
        } else {
            Shape::Letters
        }
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Mode {
    #[default]
    Normal,
    Insert,
    Visual,
    Replace,
}

/// The keys in one editor.
#[derive(Debug, Default)]
pub struct Vim {
    pub(crate) id: u64,
    pub(crate) state: State,
    /// Everything that follows the text.
    pub(crate) marks: Vec<Mark>,
    pub(crate) overwrites: bool,
    pub(crate) text_width: Option<i64>,
    pub(crate) dialog: Option<Dialog>,
    pub(crate) long_notice: Option<u64>,
    pub(crate) last_edit_end: usize,
    /// How often changes are written down. The original counts wrong at times.
    pub(crate) listeners: Option<u32>,
    pub(crate) returning: u32,
    pub(crate) notes_deletions: bool,
    /// It already did when the key was pressed. The key that begins to write is not noted itself.
    pub(crate) noted_deletions: bool,
    pub(crate) line_changes: Option<Vec<Vec<crate::editor::Change>>>,
    pub(crate) mode: Mode,
    /// Whose matches are shown.
    pub(crate) shown: Option<Rc<Pattern>>,
    pub(crate) lost: Option<Forgotten>,
    pub(crate) awaits_copy: bool,
    pub(crate) wants_focus: bool,
    pub(crate) wants_clipboard: Option<crate::actions::Pasting>,
}

/// What there was at the first fault. The original goes by it whenever something is pasted.
#[derive(Debug, Clone, Copy)]
pub struct Forgotten {
    pub is_inserting: bool,
    pub is_visual: bool,
}

pub type SharedChain = Rc<RefCell<Chain>>;
