//! The key that looks for a text in the chat or the terminal.

use gpui::{App, Context, Entity, KeyBinding, Window, actions};
use paseo_chat_view::ChatView;
use paseo_ui::overlay;
use paseo_ui::shortcut::Keyboard;
use paseo_workspaces::Subject;

use crate::screens::Screens;
use crate::terminal::TerminalPane;

actions!(chat, [Find]);

/// Paseo has it beside its shortcuts, so nobody can change it.
pub(crate) fn init(cx: &mut App) {
    let find = match Keyboard::of(cx) {
        Keyboard::Mac => "cmd-f",
        Keyboard::Other => "ctrl-f",
    };
    cx.bind_keys([KeyBinding::new(find, Find, None)]);
}

impl Screens {
    /// The key works wherever the focus is.
    pub(crate) fn hear_find(window: &Window, cx: &mut Context<Self>) {
        let (window, screens) = (window.window_handle(), cx.weak_entity());
        App::on_action(cx, move |_: &Find, cx| {
            let shown =
                |screens: &Screens, _: &App| (screens.shown_chat(), screens.shown_terminal());
            let (chat, pane) = screens.read_with(cx, shown).unwrap_or_default();
            if overlay::is_open(cx) || chat.is_none() && pane.is_none() {
                // Something else may have a use for the key.
                cx.propagate();
                return;
            }
            // The window is busy with the key.
            cx.defer(move |cx| {
                let _ = window.update(cx, |_, window, cx| {
                    if let Some(chat) = chat {
                        chat.update(cx, |chat, cx| chat.find(window, cx));
                    } else if let Some(pane) = pane {
                        pane.update(cx, |pane, cx| pane.open_search(window, cx));
                    }
                });
            });
        });
    }

    fn shown_chat(&self) -> Option<Entity<ChatView>> {
        let chat = match self.shown_subagent() {
            Some(key) => self.subagents.chats.get(&key),
            None => self.chats.get(&self.shown_agent()?),
        };
        chat.cloned()
    }

    fn shown_terminal(&self) -> Option<Entity<TerminalPane>> {
        match self.shown_tab()? {
            Subject::Terminal(id) => self.terminals.get(id).cloned(),
            _ => None,
        }
    }
}
