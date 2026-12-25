//! What an editor calls when something happens in it.

use std::rc::Rc;
use std::time::Duration;

use crate::actions::{InsertMode, Pasting};
use crate::dispatch::Origin;
use crate::editor::{Editor, PlainKey, Selected, Update};
use crate::keys::{KeyPress, name};
use crate::pattern::Pattern;
use crate::prompt::{Dialog, Reply};
use crate::session::Session;
use crate::state::{Mode, Outcome, Shared, State, Vim};

/// What a prompt was told.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Press {
    Down,
    Up,
}

impl Vim {
    pub fn new(shared: &mut Shared) -> Self {
        Self {
            id: shared.next_id(),
            state: State::new(),
            ..Self::default()
        }
    }

    /// Nothing is shown later in an editor that has no Vim keys any more.
    pub fn leave(self, shared: &mut Shared) {
        shared.highlight = None;
    }

    fn session<'a>(
        &'a mut self,
        shared: &'a mut Shared,
        editor: &'a mut dyn Editor,
    ) -> Session<'a> {
        Session::new(shared, self, editor)
    }

    /// Somebody pressed a key in the text. Says whether that was all, or else the editor does what it
    /// always does with it, also after a fault. Afterwards it calls [`Self::pressed`].
    pub fn press(
        &mut self,
        shared: &mut Shared,
        editor: &mut dyn Editor,
        press: &KeyPress,
    ) -> Outcome<bool> {
        self.noted_deletions = self.notes_deletions;
        let langmap = (!self.state.takes_literal).then_some(&shared.langmap);
        let Some(key) = name(press, langmap, shared.is_mac) else {
            return Ok(false);
        };
        let mut session = self.session(shared, editor);
        let state = &session.vim.state;
        let is_normal = !state.is_inserting && !state.is_visual;
        if key == "<Esc>" && is_normal && state.has_searched && session.vim.shown.is_some() {
            session.clear_highlight();
        }
        if key == "<C-c>" && !session.shared.is_mac && session.is_selected() {
            session.vim.awaits_copy = true;
            let text = session.selected_text();
            session.editor.copy(&text);
            return Ok(true);
        }
        session.vim.state.status += &key;
        let mut is_taken = session.press_named(&key)?;
        if !is_taken && session.vim.state.is_inserting && session.vim.overwrites {
            if press.letter().is_some_and(|letter| letter != '\n') {
                session.exchange_letter(&press.key);
                is_taken = true;
            } else if press.key == "Backspace" {
                session.press_plain(PlainKey::Left);
                is_taken = true;
            }
        }
        Ok(is_taken)
    }

    /// The editor is done with a key.
    pub fn pressed(&mut self, shared: &mut Shared, editor: &mut dyn Editor, press: &KeyPress) {
        let key = if press.key.contains("Delete") {
            PlainKey::Delete
        } else if press.key.contains("Backspace") {
            PlainKey::Backspace
        } else {
            return;
        };
        if self.notes_deletions && self.noted_deletions {
            self.session(shared, editor).note_deletion(key);
        }
    }

    /// The text or the selection changed, and it was not Vim.
    pub fn changed(&mut self, shared: &mut Shared, editor: &mut dyn Editor, update: &Update) {
        self.session(shared, editor).updated(update);
    }

    /// The copying is done that a key asked for.
    pub fn copied(&mut self, shared: &mut Shared, editor: &mut dyn Editor) -> Outcome<()> {
        if !std::mem::take(&mut self.awaits_copy) {
            return Ok(());
        }
        let mut session = self.session(shared, editor);
        if session.vim.state.is_inserting {
            session.set_caret(session.head());
            return Ok(());
        }
        session.operate(true, |vim| vim.handle("<Esc>", Origin::Person))?;
        Ok(())
    }

    /// Something is about to be pasted without Vim.
    pub fn pastes(&mut self, shared: &mut Shared, editor: &mut dyn Editor) -> Outcome<()> {
        let mut session = self.session(shared, editor);
        if let Some(lost) = &mut session.vim.lost {
            // It only seems to write from now on. The keys are commands still.
            let is_visual = lost.is_visual;
            if !std::mem::replace(&mut lost.is_inserting, true) {
                let head = session.head().beside(1);
                session.set_caret(head);
                session.seem_to_insert();
                if is_visual {
                    session.leave_visual(true)?;
                    session.set_caret(head);
                }
            }
            return Ok(());
        }
        if session.vim.state.is_inserting {
            return Ok(());
        }
        session.set_caret(session.head().beside(1));
        session.enter_insert(&InsertMode::default())
    }

    /// Here is what is in the clipboard, which [`Self::wants_clipboard`] asked for.
    pub fn paste(
        &mut self,
        shared: &mut Shared,
        editor: &mut dyn Editor,
        pasting: &Pasting,
        text: &str,
    ) -> Outcome<()> {
        let mut session = self.session(shared, editor);
        session.paste(pasting, text.to_owned())
    }

    // The row below the text.

    /// Somebody pressed a key in the prompt, or let it go. `caret` counts the units before it.
    pub fn prompt(
        &mut self,
        shared: &mut Shared,
        editor: &mut dyn Editor,
        what: Press,
        press: &KeyPress,
        value: &str,
        caret: Option<usize>,
    ) -> Outcome<Reply> {
        let Some(Dialog::Prompt(prompt)) = self.dialog.clone() else {
            return Ok(Reply::default());
        };
        let id = prompt.id;
        let mut session = self.session(shared, editor);
        if what == Press::Up {
            return session.prompt_up(prompt, press, value, caret);
        }
        let mut reply = session.prompt_down(prompt.clone(), press, value, caret)?;
        if !reply.is_taken && press.key == "Enter" {
            session.prompt_done(&prompt, value)?;
            session.close(id);
            reply.is_taken = true;
        }
        Ok(reply)
    }

    /// Somebody clicked elsewhere, or on what is said there.
    pub fn close_dialog(&mut self, shared: &mut Shared, editor: &mut dyn Editor) {
        if let Some(id) = self.dialog.as_ref().map(Dialog::id) {
            self.session(shared, editor).close(id);
        }
    }

    /// Somebody clicked on what says how expressions are read.
    pub fn switch_expressions(
        &mut self,
        shared: &mut Shared,
        editor: &mut dyn Editor,
    ) -> Outcome<()> {
        self.session(shared, editor).switch_expressions()
    }

    /// The editor looks for something without Vim.
    pub fn hide_matches(&mut self) {
        self.shown = None;
    }

    // Time.

    /// When to call [`Self::tick`].
    pub fn next_tick(&self, shared: &Shared) -> Option<Duration> {
        let highlight = shared.highlight.as_ref();
        let highlight = highlight
            .filter(|(_, id, _)| *id == self.id)
            .map(|(due, ..)| *due);
        let escape = shared
            .escape
            .filter(|(_, id)| *id == self.id)
            .map(|(due, _)| due);
        let notice = match &self.dialog {
            Some(Dialog::Notice(notice)) => notice.until,
            _ => None,
        };
        [highlight, escape, notice].into_iter().flatten().min()
    }

    /// Does what is due by now.
    pub fn tick(&mut self, shared: &mut Shared, editor: &mut dyn Editor) {
        let now = editor.now();
        let id = self.id;
        let mut session = self.session(shared, editor);
        let is_due = |due: Duration, of: u64| of == id && due <= now;
        let highlight = &mut session.shared.highlight;
        if let Some((_, _, pattern)) = highlight.take_if(|(due, of, _)| is_due(*due, *of)) {
            session.highlight(pattern);
        }
        let escape = &mut session.shared.escape;
        if escape.take_if(|(due, of)| is_due(*due, *of)).is_some()
            && session.vim.state.is_inserting
            && !session.vim.state.input.borrow().keys.is_empty()
        {
            session.clear_input();
        }
        if let Some(Dialog::Notice(notice)) = &session.vim.dialog
            && notice.until.is_some_and(|until| until <= now)
        {
            let id = notice.id;
            session.close(id);
        }
    }

    // What there is to show.

    pub const fn is_inserting(&self) -> bool {
        self.state.is_inserting
    }

    /// The next letter is meant as it is, such as one to look for.
    pub const fn takes_literal(&self) -> bool {
        self.state.takes_literal
    }

    pub const fn mode(&self) -> Mode {
        self.mode
    }

    /// The keys of a command that is not complete.
    pub fn status(&self) -> &str {
        &self.state.status
    }

    pub const fn dialog(&self) -> Option<&Dialog> {
        self.dialog.as_ref()
    }

    /// Whose matches are shown.
    pub const fn shown(&self) -> Option<&Rc<Pattern>> {
        self.shown.as_ref()
    }

    /// Where the wide caret is, and how much of the row it is high. `None` if there is a narrow one.
    pub fn wide_caret(&self, text: &str, selected: Selected) -> Option<(usize, f32)> {
        if self.state.is_inserting && !self.overwrites {
            return None;
        }
        let mut at = selected.head;
        if selected.anchor < at && !text[at..].starts_with('\n') {
            at = text.floor_char_boundary(at - 1);
        }
        let height = if self.overwrites {
            0.2
        } else if self.state.status.is_empty() {
            1.0
        } else {
            0.5
        };
        Some((at, height))
    }

    // What Vim wants from outside.

    /// The keys belong to the text again.
    pub const fn takes_focus(&mut self) -> bool {
        std::mem::replace(&mut self.wants_focus, false)
    }

    /// What [`Self::paste`] needs once the clipboard was read.
    pub const fn wants_clipboard(&mut self) -> Option<Pasting> {
        self.wants_clipboard.take()
    }
}

impl Session<'_> {
    fn seem_to_insert(&mut self) {
        self.vim.overwrites = false;
        self.set_mode(Mode::Insert);
        if !self.shared.macros.is_playing {
            *self.vim.listeners.get_or_insert(0) += 1;
            self.vim.notes_deletions = true;
        }
    }

    fn press_named(&mut self, key: &str) -> Outcome<bool> {
        if let Some(id) = self.vim.long_notice.take() {
            self.close(id);
            if key == "<CR>" {
                self.clear_input();
                return Ok(true);
            }
        }
        let is_taken = self.handle(key, Origin::Person)?;
        let state = &self.vim.state;
        if is_taken && !state.is_visual && !state.is_inserting && self.is_selected() {
            self.follow_selection();
        }
        Ok(is_taken)
    }

    /// Writes over the letter after the caret.
    fn exchange_letter(&mut self, letter: &str) {
        let mut selected = self.editor.selected();
        if selected.is_empty()
            && let Some(next) = self.editor.text()[selected.head..].chars().next()
            && next != '\n'
        {
            selected.head += next.len_utf8();
        }
        self.select(selected);
        self.replace_selection(letter);
    }
}
