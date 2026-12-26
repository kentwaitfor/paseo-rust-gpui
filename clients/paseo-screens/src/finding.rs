//! The key that looks for a text in the chat, the terminal or the file.

use gpui::{App, Context, Entity, KeyBinding, Window, actions};
use paseo_chat_view::ChatView;
use paseo_files_view::FileView;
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
            let shown = |screens: &Screens, cx: &App| {
                let file = screens
                    .shown_view(cx)
                    .filter(|file| file.read(cx).can_find());
                (screens.shown_chat(), screens.shown_terminal(), file)
            };
            let (chat, pane, file) = screens.read_with(cx, shown).unwrap_or_default();
            let has_none = chat.is_none() && pane.is_none() && file.is_none();
            if overlay::is_open(cx) || has_none {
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
                    } else if let Some(file) = file {
                        file.update(cx, |file, cx| file.find(window, cx));
                    }
                });
            });
        });
    }

    fn shown_chat(&self) -> Option<Entity<ChatView>> {
        let front = self.front_key()?;
        let chat = match front.subagent() {
            Some(key) => self.subagents.chats.get(&key),
            None => self.chats.get(&front.agent()?),
        };
        chat.cloned()
    }

    fn shown_view(&self, cx: &App) -> Option<Entity<FileView>> {
        let front = self.front_key()?;
        let Subject::File(path) = front.subject else {
            return None;
        };
        Some(self.files.get(&(front.workspace, path))?.read(cx).view())
    }

    pub(crate) fn shown_terminal(&self) -> Option<Entity<TerminalPane>> {
        self.terminals.get(&self.shown_key()?.terminal()?).cloned()
    }
}
