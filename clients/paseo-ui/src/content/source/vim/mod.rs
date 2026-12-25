//! Vim's keys in an editor, for those who turned them on.

mod hand;
mod row;

use std::cell::RefCell;
use std::rc::Rc;

use gpui::prelude::*;
use gpui::{App, Context, Entity, Focusable, Global, Keystroke, Subscription, Task, Window};
use paseo_content::source::buffer::{Kind, Step};
use paseo_vim::{Change, Dialog, KeyPress, Mode, Pattern, Press, Selected, Shared, Update, Vim};

use super::Source;
use crate::names::Name;
use crate::shortcut::Keyboard;
use crate::text_field::{self, TextField, TextFieldEvent, utf16};
use hand::Hand;

/// Registers and such are the same in all editors.
struct Common(Rc<RefCell<Shared>>);

impl Global for Common {}

fn common(cx: &mut App) -> Rc<RefCell<Shared>> {
    if let Some(common) = cx.try_global::<Common>() {
        return common.0.clone();
    }
    let shared = Shared::new(Keyboard::of(cx) == Keyboard::Mac);
    let shared = Rc::new(RefCell::new(shared));
    cx.set_global(Common(shared.clone()));
    shared
}

/// Vim's keys in one editor.
#[derive(Default)]
pub(super) enum Keys {
    #[default]
    Off,
    On(Box<On>),
    /// They do something at the moment. This is what the editor did meanwhile.
    Busy(Update),
}

pub(super) struct On {
    vim: Vim,
    field: Option<Field>,
    tick: Option<Task<()>>,
    /// A key that Vim left alone writes something next.
    writes: bool,
}

/// Where the person writes a command.
struct Field {
    id: u64,
    input: Entity<TextField>,
    _events: Subscription,
}

impl Keys {
    pub fn take_update(&mut self) -> Update {
        match self {
            Self::Busy(update) => std::mem::take(update),
            Self::Off | Self::On(_) => Update::default(),
        }
    }

    pub const fn is_busy(&self) -> bool {
        matches!(self, Self::Busy(_))
    }

    const fn vim(&self) -> Option<&Vim> {
        match self {
            Self::On(on) => Some(&on.vim),
            Self::Off | Self::Busy(_) => None,
        }
    }

    /// Whose matches are marked.
    pub fn marked(&self) -> Option<&Pattern> {
        self.vim()?.shown().map(Rc::as_ref)
    }

    /// Somebody looks for something without Vim.
    pub fn hide_matches(&mut self) {
        if let Self::On(on) = self {
            on.vim.hide_matches();
        }
    }
}

/// The key as a browser calls it. `None` if it is none that does something on its own.
fn press_of(key: &Keystroke) -> Option<KeyPress> {
    let held = key.modifiers;
    let name = match &*key.key {
        "escape" => "Escape",
        "enter" => "Enter",
        "tab" => "Tab",
        "backspace" => "Backspace",
        "delete" => "Delete",
        "insert" => "Insert",
        "left" => "ArrowLeft",
        "right" => "ArrowRight",
        "up" => "ArrowUp",
        "down" => "ArrowDown",
        "home" => "Home",
        "end" => "End",
        "pageup" => "PageUp",
        "pagedown" => "PageDown",
        "space" => " ",
        _ => "",
    };
    let mut letters = key.key.chars();
    let first = letters.next()?;
    let is_letter = letters.next().is_none();
    let is_function = first == 'f' && key.key[1..].parse::<u8>().is_ok();
    let written = key.key_char.as_ref();
    let written = written.filter(|_| !held.control && !held.platform);
    let name = if !name.is_empty() {
        name.to_owned()
    } else if let Some(written) = written {
        written.clone()
    } else if is_letter && !held.shift {
        key.key.clone()
    } else if is_letter || is_function {
        key.key.to_uppercase()
    } else {
        return None;
    };
    Some(KeyPress {
        key: name,
        // Only its end matters, for letters that are not on an American keyboard.
        code: key.key.to_uppercase(),
        ctrl: held.control,
        alt: held.alt,
        meta: held.platform,
        shift: held.shift,
    })
}

impl Source {
    /// Turns Vim's keys on or off. Turning them on begins in the normal mode.
    pub fn use_vim(&mut self, is_on: bool, cx: &mut Context<Self>) {
        let shared = common(cx);
        let mut shared = shared.borrow_mut();
        if let Keys::On(on) = std::mem::take(&mut self.keys) {
            on.vim.leave(&mut shared);
        }
        if is_on && self.is_editable {
            self.keys = Keys::On(Box::new(On {
                vim: Vim::new(&mut shared),
                field: None,
                tick: None,
                writes: false,
            }));
        }
        cx.notify();
    }

    /// What Vim's keys do at the moment, if they are on.
    pub fn vim_mode(&self) -> Option<Mode> {
        self.keys.vim().map(Vim::mode)
    }

    /// Where the wide caret is, and how much of the row it is high.
    pub(super) fn wide_caret(&self) -> Option<(usize, f32)> {
        let selection = self.buffer.selection();
        let selected = Selected {
            anchor: selection.anchor,
            head: selection.head,
        };
        self.keys.vim()?.wide_caret(self.text(), selected)
    }

    /// Lets Vim do something. The owner only hears of it once it is done.
    fn with_vim<T>(
        &mut self,
        cx: &mut Context<Self>,
        work: impl FnOnce(&mut Vim, &mut Shared, &mut Hand) -> T,
    ) -> Option<T> {
        let mut on = match std::mem::take(&mut self.keys) {
            Keys::On(on) => on,
            other => {
                self.keys = other;
                return None;
            }
        };
        self.keys = Keys::Busy(Update::default());
        let shared = common(cx);
        let shared = &mut *shared.borrow_mut();
        let clipboard = |cx: &App| cx.read_from_clipboard().and_then(|item| item.text());
        let mut hand = Hand::new(self, cx);
        let result = work(&mut on.vim, shared, &mut hand);
        hand.finish();
        if let Some(pasting) = on.vim.wants_clipboard()
            && let Some(text) = clipboard(cx)
        {
            let mut hand = Hand::new(self, cx);
            // The original has nothing to say about a fault either.
            let _ = on
                .vim
                .paste(shared, &mut hand, &pasting, &super::editing::plain(&text));
            hand.finish();
        }
        self.keys = Keys::On(on);
        self.announce(cx);
        Some(result)
    }

    /// The same, where there may be something else in the row below the text afterwards.
    fn with_vim_in<T>(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
        work: impl FnOnce(&mut Vim, &mut Shared, &mut Hand) -> T,
    ) -> Option<T> {
        let result = self.with_vim(cx, work)?;
        self.follow_dialog(window, cx);
        self.wait_for_vim(window, cx);
        Some(result)
    }

    /// The editor did something without Vim, or for it.
    pub(super) fn tell_vim(&mut self, update: Update, cx: &mut Context<Self>) {
        if let Keys::Busy(heard) = &mut self.keys {
            *heard = update;
            return;
        }
        self.with_vim(cx, |vim, shared, hand| vim.changed(shared, hand, &update));
    }

    /// What is selected may be something else now.
    pub(super) fn tell_vim_selected(&mut self, cx: &mut Context<Self>) {
        let update = Update {
            changes: Vec::new(),
            selects: true,
        };
        self.tell_vim(update, cx);
    }

    /// Whether Vim has a use for the key. If not, the editor does what it always does with it.
    pub(super) fn press_vim(
        &mut self,
        press: &KeyPress,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let is_taken = self.with_vim_in(window, cx, |vim, shared, hand| {
            // After a fault, the editor does it as well.
            vim.press(shared, hand, press).unwrap_or_default()
        });
        let is_taken = is_taken.unwrap_or_default();
        if is_taken {
            self.end_press(press, window, cx);
        } else if let Keys::On(on) = &mut self.keys {
            on.writes = true;
        }
        is_taken
    }

    /// Nothing else happens because of the key.
    pub(super) fn end_press(
        &mut self,
        press: &KeyPress,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.with_vim_in(window, cx, |vim, shared, hand| {
            vim.pressed(shared, hand, press);
            vim.copied(shared, hand)
        });
    }

    /// The key as Vim knows it, if its keys are on.
    pub(super) fn vim_press(&self, key: &Keystroke) -> Option<KeyPress> {
        self.keys.vim()?;
        press_of(key)
    }

    /// An input method wrote something. Vim takes one letter for a key, unless it was pressed as one before. Says
    /// whether nothing is left to write.
    pub(super) fn write_vim(
        &mut self,
        text: &str,
        is_done: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let Keys::On(on) = &mut self.keys else {
            return false;
        };
        let was_pressed = std::mem::take(&mut on.writes);
        let is_letter = text.encode_utf16().count() == 1;
        if was_pressed || !is_letter || on.vim.is_inserting() {
            return false;
        }
        if !is_done && on.vim.takes_literal() {
            return false;
        }
        if self.buffer.composing().is_some() {
            let now = (self.clock)(cx);
            self.buffer.write(None, "", Kind::Composing, now);
            self.changed(cx);
        }
        self.press_vim(&KeyPress::new(text), window, cx);
        true
    }

    /// Something is pasted without Vim.
    pub(super) fn paste_beside_vim(&mut self, cx: &mut Context<Self>) {
        self.with_vim(cx, |vim, shared, hand| vim.pastes(shared, hand));
    }

    // The row below the text.

    /// There may be another field to write in now, or none.
    fn follow_dialog(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Keys::On(on) = &mut self.keys else {
            return;
        };
        let prompt = match on.vim.dialog() {
            Some(Dialog::Prompt(prompt)) => Some((prompt.id, prompt.value.clone())),
            _ => None,
        };
        let wants_focus = on.vim.takes_focus();
        let known = on.field.as_ref().map(|field| field.id);
        if known != prompt.as_ref().map(|(id, _)| *id) {
            on.field = None;
            let field = prompt.map(|(id, value)| self.new_field(id, &value, window, cx));
            if let Some(Field { input, .. }) = &field {
                input.read(cx).focus_handle(cx).focus(window, cx);
            }
            if let Keys::On(on) = &mut self.keys {
                on.field = field;
            }
        } else if wants_focus && prompt.is_none() {
            window.focus(&self.focus, cx);
        }
        if wants_focus && self.field().is_none() {
            window.focus(&self.focus, cx);
        }
    }

    fn field(&self) -> Option<&Field> {
        match &self.keys {
            Keys::On(on) => on.field.as_ref(),
            Keys::Off | Keys::Busy(_) => None,
        }
    }

    fn new_field(
        &self,
        id: u64,
        value: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Field {
        let source = cx.weak_entity();
        let name = Name::of(self.name.as_str(), "vim-field");
        let input = cx.new(|cx| {
            let kind = text_field::Kind::Line;
            let field = TextField::new(name, "Vim command", kind, window, cx);
            let mut field = field.on_key(move |key, window, cx| {
                let taken = source.update(cx, |source, cx| {
                    source.press_field(id, Press::Down, key, window, cx)
                });
                taken.unwrap_or_default()
            });
            field.set_text(value, window, cx);
            field
        });
        let events = cx.subscribe_in(&input, window, move |source, input, event, window, cx| {
            let is_left = *event == TextFieldEvent::Blurred
                && !input.focus_handle(cx).is_focused(window)
                && source.field().is_some_and(|field| field.id == id);
            if is_left {
                source.close_dialog(window, cx);
            }
        });
        Field {
            id,
            input,
            _events: events,
        }
    }

    /// Tells whether the field shall not have the key.
    fn press_field(
        &mut self,
        id: u64,
        what: Press,
        key: &Keystroke,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let field = self.field().filter(|field| field.id == id);
        let (Some(field), Some(press)) = (field, press_of(key)) else {
            return false;
        };
        let input = field.input.clone();
        let written = input.read(cx);
        let value = written.text().to_owned();
        let caret = utf16::from(&value, written.selection().end);
        let reply = self.with_vim_in(window, cx, |vim, shared, hand| {
            vim.prompt(shared, hand, what, &press, &value, Some(caret))
        });
        let reply = reply.and_then(Result::ok).unwrap_or_default();
        let is_there = self.field().is_some_and(|field| field.id == id);
        if let Some(value) = reply.value.filter(|_| is_there) {
            input.update(cx, |input, cx| {
                input.set_text(&value, window, cx);
                if let Some(caret) = reply.caret {
                    let caret = utf16::to(&value, caret);
                    input.select(caret..caret, window, cx);
                }
            });
        }
        reply.is_taken
    }

    fn close_dialog(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.with_vim_in(window, cx, |vim, shared, hand| {
            vim.close_dialog(shared, hand);
        });
    }

    fn switch_expressions(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.with_vim_in(window, cx, |vim, shared, hand| {
            vim.switch_expressions(shared, hand)
        });
    }

    /// Something can be due later, such as the end of a message.
    fn wait_for_vim(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let now = (self.clock)(cx);
        let shared = common(cx);
        let Keys::On(on) = &mut self.keys else {
            return;
        };
        let due = on.vim.next_tick(&shared.borrow());
        on.tick = due.map(|due| {
            let left = due.saturating_sub(now);
            cx.spawn_in(window, async move |source, cx| {
                cx.background_executor().timer(left).await;
                // The editor may be gone by then.
                let _ = source.update_in(cx, |source, window, cx| {
                    source.with_vim_in(window, cx, |vim, shared, hand| vim.tick(shared, hand));
                });
            })
        });
    }

    /// The caret goes up and down from where it is now.
    pub(super) fn forget_way(&mut self) {
        self.ends_row = false;
        self.wanted_x = None;
        self.side = None;
    }

    /// Goes on with the text after it changed. The owner hears of it later.
    pub(super) fn follow_steps(&mut self) -> Vec<Change> {
        let steps = self.buffer.take_steps();
        if let Some(laid) = &mut self.laid {
            for step in &steps {
                laid.document.follow(step);
            }
        }
        let changes = steps.iter().flat_map(|Step { changes, .. }| changes);
        let changes = changes.map(|change| Change {
            range: change.range.clone(),
            added: change.added.clone(),
        });
        let changes = changes.collect();
        self.steps.extend(steps);
        changes
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_are_called_as_in_a_browser() {
        for (keys, written, name) in [
            ("a", Some("a"), "a"),
            ("shift-a", Some("A"), "A"),
            ("ctrl-a", None, "a"),
            ("ctrl-shift-a", None, "A"),
            ("shift-4", Some("$"), "$"),
            ("alt-s", Some("ß"), "ß"),
            ("enter", Some("\n"), "Enter"),
            ("space", Some(" "), " "),
            ("pageup", None, "PageUp"),
            ("f3", None, "F3"),
        ] {
            let mut key = Keystroke::parse(keys).expect("keys");
            key.key_char = written.map(str::to_owned);
            assert_eq!(press_of(&key).expect("a key").key, name, "{keys}");
        }
        let shift = Keystroke::parse("shift").expect("a key");
        assert!(press_of(&shift).is_none());
    }
}
