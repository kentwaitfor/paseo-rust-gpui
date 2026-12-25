//! What was copied, deleted and recorded, and what was typed after `:` and `/`.

use std::cell::RefCell;
use std::rc::Rc;

use crate::editor::PlainKey;
use crate::units::{is_latin, is_upper};

/// Things with a letter as their name, in the order in which JavaScript goes through them.
#[derive(Debug, Clone)]
pub struct Named<T>(Vec<(char, T)>);

impl<T> Default for Named<T> {
    fn default() -> Self {
        Self(Vec::new())
    }
}

impl<T> Named<T> {
    pub fn get(&self, name: char) -> Option<&T> {
        self.0
            .iter()
            .find(|(key, _)| *key == name)
            .map(|(_, value)| value)
    }

    pub fn get_mut(&mut self, name: char) -> Option<&mut T> {
        self.0
            .iter_mut()
            .find(|(key, _)| *key == name)
            .map(|(_, value)| value)
    }

    pub fn set(&mut self, name: char, value: T) {
        match self.get_mut(name) {
            Some(before) => *before = value,
            None => self.0.push((name, value)),
        }
    }

    pub fn remove(&mut self, name: char) {
        self.0.retain(|(key, _)| *key != name);
    }

    pub fn iter(&self) -> impl Iterator<Item = (char, &T)> {
        let named = |digit| self.get(digit).map(|value| (digit, value));
        let others = self.0.iter().filter(|(key, _)| !key.is_ascii_digit());
        ('0'..='9')
            .filter_map(named)
            .chain(others.map(|(key, value)| (*key, value)))
    }
}

/// Something that was done while inserting.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Typed {
    Text(String),
    /// It was written over what was there.
    Over(String),
    /// The caret ends so far before the end of it.
    Around(String, i64),
    Key(PlainKey),
}

/// What was done since the insert mode began. The original has one list of it in several places.
#[derive(Debug, Clone, Default)]
pub struct Inserted {
    pub changes: Rc<RefCell<Vec<Typed>>>,
    /// The caret moves because of a change.
    pub expects_move: bool,
}

#[derive(Debug, Clone, Default)]
pub struct Register {
    /// Keys that are played from here can add more.
    pub keys: Rc<RefCell<Vec<String>>>,
    pub inserted: Vec<Inserted>,
    pub queries: Vec<String>,
    pub linewise: bool,
    pub blockwise: bool,
}

impl Register {
    pub fn new(text: &str, linewise: bool, blockwise: bool) -> Self {
        Self {
            keys: Rc::new(RefCell::new(vec![text.to_owned()])),
            linewise,
            blockwise,
            ..Self::default()
        }
    }

    pub fn set(&mut self, text: &str, linewise: bool, blockwise: bool) {
        self.keys = Rc::new(RefCell::new(vec![text.to_owned()]));
        self.linewise = linewise;
        self.blockwise = blockwise;
    }

    pub fn push(&mut self, text: &str, linewise: bool) {
        if linewise {
            if !self.linewise {
                self.keys.borrow_mut().push("\n".to_owned());
            }
            self.linewise = true;
        }
        self.keys.borrow_mut().push(text.to_owned());
    }

    pub fn clear(&mut self) {
        let blockwise = self.blockwise;
        *self = Self {
            blockwise,
            ..Self::default()
        };
    }

    pub fn text(&self) -> String {
        self.keys.borrow().concat()
    }
}

/// What was done with a text that goes into a register.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Taken {
    Copied,
    Removed,
}

pub const UNNAMED: char = '"';

#[derive(Debug)]
pub struct Registers {
    pub all: Named<Register>,
}

impl Default for Registers {
    fn default() -> Self {
        let mut all = Named::default();
        for name in [UNNAMED, '.', ':', '/', '+'] {
            all.set(name, Register::new("", false, false));
        }
        Self { all }
    }
}

pub fn is_register(name: char) -> bool {
    "-\".:_/+".contains(name) || is_latin(name)
}

impl Registers {
    /// The register with this name, or else the one without.
    pub fn get(&mut self, name: Option<char>) -> &mut Register {
        let name = name.filter(|name| is_register(*name)).unwrap_or(UNNAMED);
        let name = name.to_ascii_lowercase();
        if self.all.get(name).is_none() {
            self.all.set(name, Register::new("", false, false));
        }
        self.all.get_mut(name).expect("it was put there")
    }

    pub fn push(&mut self, name: Option<char>, taken: Taken, text: &str, lines: bool, block: bool) {
        if name == Some('_') {
            return;
        }
        let mut text = text.to_owned();
        if lines && !text.ends_with('\n') {
            text.push('\n');
        }
        let Some(name) = name.filter(|name| is_register(*name)) else {
            match taken {
                Taken::Copied => self.all.set('0', Register::new(&text, lines, block)),
                Taken::Removed if !text.contains('\n') => {
                    self.all.set('-', Register::new(&text, lines, false));
                }
                Taken::Removed => {
                    for name in ('2'..='9').rev() {
                        let before = char::from(name as u8 - 1);
                        let before = self.get(Some(before)).clone();
                        self.all.set(name, before);
                    }
                    self.all.set('1', Register::new(&text, lines, false));
                }
            }
            self.get(None).set(&text, lines, block);
            return;
        };
        let register = self.get(Some(name));
        if is_upper(name) {
            register.push(&text, lines);
        } else {
            register.set(&text, lines, block);
        }
        let text = register.text();
        self.get(None).set(&text, lines, false);
    }
}

/// What was typed into a prompt before.
#[derive(Debug, Default)]
pub struct History {
    all: Vec<String>,
    at: i64,
    prefix: Option<String>,
}

impl History {
    /// The next one that starts like what was typed first.
    pub fn next(&mut self, typed: &str, up: bool) -> String {
        let prefix = self.prefix.get_or_insert_with(|| typed.to_owned()).clone();
        let step = if up { -1 } else { 1 };
        let mut at = self.at + step;
        while let Some(entry) = usize::try_from(at).ok().and_then(|at| self.all.get(at)) {
            if entry.starts_with(&prefix) {
                self.at = at;
                return entry.clone();
            }
            at += step;
        }
        if at >= self.all.len() as i64 {
            self.at = self.all.len() as i64;
            return prefix;
        }
        typed.to_owned()
    }

    pub fn push(&mut self, typed: &str) {
        self.all.retain(|entry| entry != typed);
        if !typed.is_empty() {
            self.all.push(typed.to_owned());
        }
    }

    pub fn reset(&mut self) {
        self.prefix = None;
        self.at = self.all.len() as i64;
    }
}
