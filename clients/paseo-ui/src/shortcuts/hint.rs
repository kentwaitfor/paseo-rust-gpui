//! The keys beside what they do.

use gpui::prelude::*;
use gpui::{App, Div, Pixels, div};
use paseo_shortcuts::Action;

use super::{ShortcutStore, platform};
use crate::shortcut::{Keyboard, Shortcut, badge};
use crate::theme::ActiveTheme;

/// Which keys to write beside something.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KeyHint {
    /// Always these. Paseo also writes some that a person can change this way.
    Always(Shortcut),
    /// Those that the action has at the moment.
    Of(Action),
}

impl From<Shortcut> for KeyHint {
    fn from(shortcut: Shortcut) -> Self {
        Self::Always(shortcut)
    }
}

impl From<Action> for KeyHint {
    fn from(action: Action) -> Self {
        Self::Of(action)
    }
}

/// How the keys of an action are written, each of several on its own. `None` if it has none.
pub fn written(action: Action, cx: &App) -> Option<Vec<String>> {
    let (store, platform) = (ShortcutStore::of(cx), platform(cx));
    let keys = store.shortcuts().read(cx).keys_of(action, platform)?;
    Some(keys.shown(platform.is_mac))
}

impl KeyHint {
    /// `None` if there are no keys.
    pub fn draw(self, line: Pixels, cx: &App) -> Option<Div> {
        let theme = cx.theme();
        let keys = match self {
            Self::Always(shortcut) => vec![shortcut.written(Keyboard::of(cx)).into()],
            Self::Of(action) => written(action, cx)?,
        };
        let mut badges = keys.into_iter().map(|keys| badge(keys, line, theme));
        Some(match badges.len() {
            1 => badges.next()?,
            _ => div()
                .flex()
                .flex_wrap()
                .items_center()
                .gap_1()
                .children(badges),
        })
    }
}
