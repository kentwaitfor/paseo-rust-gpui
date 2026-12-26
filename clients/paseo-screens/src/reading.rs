//! What the user chose for chats and files, and where they open.

use gpui::{App, Global};
use paseo_chat_view::Shows;

use crate::side::Beside;

/// Set this whenever the user chooses something else. Without it, all is as in a new app.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Reading {
    pub shows: Shows,
    /// The outline beside the chat.
    pub has_outline: bool,
    /// In the editor for files.
    pub has_vim_keys: bool,
    /// What opens in a pane at the side.
    pub beside: Beside,
}

impl Default for Reading {
    fn default() -> Self {
        Self {
            shows: Shows::default(),
            has_outline: true,
            has_vim_keys: false,
            beside: Beside::default(),
        }
    }
}

impl Global for Reading {}

impl Reading {
    pub(crate) fn of(cx: &App) -> Self {
        cx.try_global().copied().unwrap_or_default()
    }

    /// The chat that is to see follows at once.
    pub fn set(self, cx: &mut App) {
        if Self::of(cx) != self {
            cx.set_global(self);
        }
    }
}
