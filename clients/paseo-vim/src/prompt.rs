//! The row below the text: what is asked there, and what is said.

use std::rc::Rc;
use std::time::Duration;

use crate::ex::Replacing;
use crate::keys::{KeyPress, browser_key, name};
use crate::pattern::Pattern;
use crate::session::Session;
use crate::state::Outcome;

const NOTICE_TIME: Duration = Duration::from_secs(15);

/// What is in the row.
#[derive(Debug, Clone)]
pub enum Dialog {
    Prompt(Prompt),
    Notice(Notice),
    /// The keys go into this register.
    Recording {
        id: u64,
        register: char,
    },
}

impl Dialog {
    pub const fn id(&self) -> u64 {
        match self {
            Self::Prompt(prompt) => prompt.id,
            Self::Notice(notice) => notice.id,
            Self::Recording { id, .. } => *id,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Notice {
    pub id: u64,
    pub text: String,
    /// It stays until the next key.
    pub is_long: bool,
    pub until: Option<Duration>,
}

#[derive(Debug, Clone)]
pub struct Prompt {
    pub id: u64,
    /// What is written there at first.
    pub value: String,
    pub asks: Asks,
}

#[derive(Debug, Clone)]
pub enum Asks {
    Search(Searching),
    Command,
    /// Whether to replace each match.
    Replace(Box<Replacing>),
}

/// How it was before somebody began to search.
#[derive(Debug, Clone)]
pub struct Searching {
    pub forward: bool,
    query: Option<Rc<Pattern>>,
    scrolled: (f64, f64),
    typed: String,
}

/// What a prompt does with a key.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Reply {
    /// The key does nothing else.
    pub is_taken: bool,
    /// What is written in the prompt now.
    pub value: Option<String>,
    /// How many units come before the caret in it.
    pub caret: Option<usize>,
}

impl Prompt {
    /// What is before the place to write in. The middle of it is bold.
    pub fn label(&self) -> [&str; 3] {
        match &self.asks {
            Asks::Search(Searching { forward: true, .. }) => ["/", "", ""],
            Asks::Search(_) => ["?", "", ""],
            Asks::Command => [":", "", ""],
            Asks::Replace(replacing) => ["replace with ", &replacing.with, " (y/n/a/q/l)"],
        }
    }
}

impl Reply {
    fn write(value: String, caret: Option<usize>) -> Self {
        let caret = caret.filter(|caret| *caret != 0);
        let caret = caret.map(|caret| caret.min(value.encode_utf16().count()));
        Self {
            is_taken: true,
            value: Some(value),
            caret,
        }
    }

    fn taken() -> Self {
        Self {
            is_taken: true,
            ..Self::default()
        }
    }
}

impl Session<'_> {
    // What is said.

    pub fn notify(&mut self, text: String) {
        self.notify_for(text, false);
    }

    pub fn notify_for(&mut self, text: String, is_long: bool) {
        let id = self.shared.next_id();
        let until = (!is_long).then(|| self.editor.now() + NOTICE_TIME);
        if is_long {
            self.vim.long_notice = Some(id);
        }
        self.open(Dialog::Notice(Notice {
            id,
            text,
            is_long,
            until,
        }));
    }

    pub fn show_recording(&mut self, register: char) -> u64 {
        let id = self.shared.next_id();
        self.open(Dialog::Recording { id, register });
        id
    }

    fn open(&mut self, dialog: Dialog) {
        self.vim.wants_focus |= matches!(self.vim.dialog, Some(Dialog::Prompt(_)));
        self.vim.dialog = Some(dialog);
    }

    pub fn close(&mut self, id: u64) {
        if self
            .shared
            .virtual_prompt
            .as_ref()
            .is_some_and(|prompt| prompt.id == id)
        {
            self.shared.virtual_prompt = None;
        } else if self
            .vim
            .dialog
            .as_ref()
            .is_some_and(|dialog| dialog.id() == id)
        {
            self.vim.wants_focus |= matches!(self.vim.dialog, Some(Dialog::Prompt(_)));
            self.vim.dialog = None;
        }
    }

    // What is asked.

    /// While a mapping is followed, its keys go into the prompt, and nobody sees it until it is done.
    pub fn show_prompt(&mut self, prompt: Prompt) {
        if self.shared.following.is_empty() {
            self.vim.wants_focus = false;
            self.vim.dialog = Some(Dialog::Prompt(prompt));
        } else {
            self.shared.virtual_prompt = Some(prompt);
        }
    }

    pub fn ask(&mut self, asks: Asks, value: &str) {
        let id = self.shared.next_id();
        self.show_prompt(Prompt {
            id,
            value: value.to_owned(),
            asks,
        });
    }

    pub fn ask_query(&mut self, forward: bool) {
        let page = self.editor.page();
        let searching = Searching {
            forward,
            query: self.shared.query.clone(),
            scrolled: (page.left, page.top),
            typed: String::new(),
        };
        self.ask(Asks::Search(searching), "");
    }

    pub fn ask_command(&mut self) {
        let value = if self.vim.state.is_visual {
            "'<,'>"
        } else {
            ""
        };
        self.ask(Asks::Command, value);
    }

    fn put_back(&mut self, prompt: Prompt) {
        if let Some(virtual_prompt) = &mut self.shared.virtual_prompt {
            if virtual_prompt.id == prompt.id {
                *virtual_prompt = prompt;
            }
        } else if let Some(Dialog::Prompt(shown)) = &mut self.vim.dialog
            && shown.id == prompt.id
        {
            *shown = prompt;
        }
    }

    pub fn prompt_down(
        &mut self,
        mut prompt: Prompt,
        press: &KeyPress,
        value: &str,
        caret: Option<usize>,
    ) -> Outcome<Reply> {
        let name = name(press, None, self.shared.is_mac).unwrap_or_default();
        let id = prompt.id;
        let leaves = matches!(name.as_str(), "<Esc>" | "<C-c>" | "<C-[>")
            || name == "<BS>" && value.is_empty();
        match &mut prompt.asks {
            Asks::Replace(replacing) => {
                self.answer_replacing(replacing, &name, id)?;
                self.put_back(prompt);
                Ok(Reply::taken())
            }
            Asks::Search(searching) => Ok(if leaves {
                self.shared.searched.push(value);
                self.shared.searched.reset();
                let before = searching
                    .query
                    .as_ref()
                    .map(|query| query.source().to_owned());
                self.set_query(&before.unwrap_or_default(), false, false)
                    .map_err(|error| crate::state::Fault(error.0))?;
                self.clear_highlight();
                self.scroll_back(searching);
                self.clear_input();
                self.close(id);
                Reply::taken()
            } else {
                match name.as_str() {
                    "<Up>" | "<Down>" => Reply::taken(),
                    "<C-u>" => Reply::write(String::new(), None),
                    _ => Reply::default(),
                }
            }),
            Asks::Command => Ok(if leaves {
                self.shared.commanded.push(value);
                self.shared.commanded.reset();
                self.clear_input();
                self.clear_highlight();
                self.close(id);
                Reply::taken()
            } else {
                match name.as_str() {
                    "<Up>" | "<Down>" => {
                        let next = self.shared.commanded.next(value, name == "<Up>");
                        Reply::write(next, caret)
                    }
                    "<C-u>" => Reply::write(String::new(), None),
                    "" | "<Left>" | "<Right>" => Reply::default(),
                    _ => {
                        self.shared.commanded.reset();
                        Reply::default()
                    }
                }
            }),
        }
    }

    fn scroll_back(&mut self, searching: &Searching) {
        let (left, top) = searching.scrolled;
        self.editor.scroll_to(Some(left), Some(top));
    }

    pub fn prompt_up(
        &mut self,
        mut prompt: Prompt,
        press: &KeyPress,
        value: &str,
        caret: Option<usize>,
    ) -> Outcome<Reply> {
        match &mut prompt.asks {
            Asks::Replace(_) => Ok(Reply::default()),
            Asks::Command => {
                self.preview_command(value);
                Ok(Reply::default())
            }
            Asks::Search(searching) => {
                let name = name(press, None, self.shared.is_mac).unwrap_or_default();
                let mut reply = Reply::default();
                value.clone_into(&mut searching.typed);
                match name.as_str() {
                    "<Up>" | "<Down>" => {
                        let next = self.shared.searched.next(value, name == "<Up>");
                        next.clone_into(&mut searching.typed);
                        reply = Reply::write(next, caret);
                        reply.is_taken = false;
                    }
                    "" | "<Left>" | "<Right>" => {}
                    _ => self.shared.searched.reset(),
                }
                let searching = searching.clone();
                self.put_back(prompt);
                self.preview_search(&searching)?;
                Ok(reply)
            }
        }
    }

    /// Shows the first match of what is typed.
    fn preview_search(&mut self, searching: &Searching) -> Outcome<()> {
        let query = self
            .set_query(&searching.typed, true, true)
            .unwrap_or_default();
        if let Some(query) = query {
            let found = self.find_next(!searching.forward, &query, 1)?;
            let found = found.map(|pos| self.index(pos));
            self.editor.reveal(found);
        } else {
            self.clear_highlight();
            self.scroll_back(searching);
        }
        Ok(())
    }

    /// Shows what a substitution would change.
    fn preview_command(&mut self, typed: &str) {
        // The original does not say anything about commands that are not complete.
        let Ok((command, rest)) = self.parse_command(typed) else {
            return;
        };
        if command.name != "s" {
            self.clear_highlight();
            return;
        }
        let mut letters = rest.chars();
        if letters.next().is_none() {
            return;
        }
        if let Ok(Some(pattern)) = self.read_query(letters.as_str(), true, true) {
            self.highlight_soon(&Rc::new(pattern));
        }
    }

    /// Reads expressions the other way from now on.
    pub fn switch_expressions(&mut self) -> Outcome<()> {
        let is_on = self.shared.reads_javascript();
        let value = crate::state::Setting::Bool(!is_on);
        self.shared.options.insert("pcre".to_owned(), value);
        if let Some(Dialog::Prompt(prompt)) = &self.vim.dialog
            && let Asks::Search(searching) = &prompt.asks
        {
            let searching = searching.clone();
            self.preview_search(&searching)?;
        }
        Ok(())
    }

    /// Takes what was typed.
    pub fn prompt_done(&mut self, prompt: &Prompt, value: &str) -> Outcome<()> {
        match &prompt.asks {
            Asks::Replace(_) => Ok(()),
            Asks::Search(searching) => {
                self.scroll_back(searching);
                self.search_for(value, true)?;
                let macros = &self.shared.macros;
                if macros.recording.is_some() && !macros.is_playing {
                    let latest = macros.latest;
                    self.shared
                        .registers
                        .get(latest)
                        .queries
                        .push(value.to_owned());
                }
                Ok(())
            }
            Asks::Command => {
                self.shared.commanded.push(value);
                self.shared.commanded.reset();
                self.run_command(value, None)?;
                self.clear_input();
                self.clear_highlight();
                Ok(())
            }
        }
    }

    /// Types a key of a mapping into the prompt that nobody sees.
    pub fn send_to_prompt(&mut self, key: &str) -> Outcome<()> {
        let Some(mut prompt) = self.shared.virtual_prompt.clone() else {
            return Ok(());
        };
        let mut typed = key;
        if let Some(rest) = key.strip_prefix('<') {
            let name = rest
                .trim_end_matches('>')
                .rsplit('-')
                .next()
                .unwrap_or_default();
            let name = name.to_lowercase();
            typed = match (name.as_str(), browser_key(&name)) {
                ("lt", _) => "<",
                ("space", _) => " ",
                ("cr", _) => "\n",
                (_, Some(name)) => {
                    let press = KeyPress::new(name);
                    let caret = Some(prompt.value.encode_utf16().count());
                    for is_down in [true, false] {
                        let Some(prompt) = self.shared.virtual_prompt.clone() else {
                            return Ok(());
                        };
                        let value = prompt.value.clone();
                        let reply = if is_down {
                            self.prompt_down(prompt, &press, &value, caret)?
                        } else {
                            self.prompt_up(prompt, &press, &value, caret)?
                        };
                        if let Some(prompt) = &mut self.shared.virtual_prompt
                            && let Some(value) = reply.value
                        {
                            prompt.value = value;
                        }
                    }
                    return Ok(());
                }
                _ => key,
            };
        }
        if typed == "\n" {
            self.shared.virtual_prompt = None;
            let value = prompt.value.clone();
            return self.prompt_done(&prompt, &value);
        }
        prompt.value += typed;
        self.shared.virtual_prompt = Some(prompt);
        Ok(())
    }
}
