//! Keys that do something, as they are written beside what they do.

use gpui::prelude::*;
use gpui::{App, Div, Global, Pixels, SharedString, div, px};

use crate::theme::{Theme, radius};
use crate::tight::tight;

/// Which keys a keyboard has. In a browser, only the page can tell.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Keyboard {
    Mac,
    Other,
}

impl Global for Keyboard {}

impl Keyboard {
    pub const NATIVE: Self = if cfg!(any(target_os = "macos", target_os = "ios")) {
        Self::Mac
    } else {
        Self::Other
    };

    pub fn of(cx: &App) -> Self {
        *cx.global()
    }
}

/// A key that does something, mostly together with Command, or with Control where there is no such
/// key.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Shortcut {
    mac: &'static str,
    other: &'static str,
    is_alone: bool,
    has_shift: bool,
}

impl Shortcut {
    pub const fn new(mac: &'static str, other: &'static str) -> Self {
        Self {
            mac,
            other,
            is_alone: false,
            has_shift: false,
        }
    }

    pub const fn same(key: &'static str) -> Self {
        Self::new(key, key)
    }

    /// Without Command or Control.
    pub const fn alone(key: &'static str) -> Self {
        Self {
            is_alone: true,
            ..Self::same(key)
        }
    }

    pub const fn shifted(self) -> Self {
        Self {
            has_shift: true,
            ..self
        }
    }

    pub fn written(self, keyboard: Keyboard) -> SharedString {
        let (shift, command, key) = match keyboard {
            Keyboard::Mac => ("⇧", "⌘", self.mac),
            Keyboard::Other => ("Shift+", "Ctrl+", self.other),
        };
        let shift = if self.has_shift { shift } else { "" };
        let command = if self.is_alone { "" } else { command };
        match keyboard {
            Keyboard::Mac => format!("{shift}{command}{key}").into(),
            Keyboard::Other => format!("{command}{shift}{key}").into(),
        }
    }

    /// They look like this wherever they are written.
    pub fn badge(self, keyboard: Keyboard, line: Pixels, theme: &Theme) -> Div {
        badge(self.written(keyboard), line, theme)
    }
}

/// Keys that are written already.
pub(crate) fn badge(keys: impl Into<SharedString>, line: Pixels, theme: &Theme) -> Div {
    div()
        .px_1()
        .py(px(2.))
        .rounded(radius::MD)
        .bg(theme.colors.surface3.alpha(0.5))
        .text_size(theme.font_sizes.sm)
        .line_height(line)
        .text_color(theme.colors.foreground_muted)
        .child(tight(keys))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_writes_the_keys_as_the_system_does() {
        let search = Shortcut::same("K");
        assert_eq!(search.written(Keyboard::Mac), "⌘K");
        assert_eq!(search.written(Keyboard::Other), "Ctrl+K");
        assert_eq!(Shortcut::alone("Esc").written(Keyboard::Mac), "Esc");
        let mode = Shortcut::alone("Tab").shifted();
        assert_eq!(mode.written(Keyboard::Mac), "⇧Tab");
        assert_eq!(mode.written(Keyboard::Other), "Shift+Tab");
        let level = Shortcut::same("/").shifted();
        assert_eq!(level.written(Keyboard::Mac), "⇧⌘/");
        assert_eq!(level.written(Keyboard::Other), "Ctrl+Shift+/");
    }
}
