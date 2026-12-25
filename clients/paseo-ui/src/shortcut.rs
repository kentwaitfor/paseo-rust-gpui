//! Keys that do something, as they are written beside what they do.

use gpui::prelude::*;
use gpui::{App, Div, Global, Pixels, SharedString, div, px};

use crate::theme::{Theme, radius};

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

/// A key that does something, mostly together with others.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Shortcut {
    mac: &'static str,
    other: &'static str,
    with: With,
}

/// What is held on a Mac. Other keyboards have Control for the first two.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum With {
    Command,
    Control,
    Nothing,
}

impl Shortcut {
    pub const fn same(key: &'static str) -> Self {
        Self::new(key, key)
    }

    /// With Command, or with Control where there is no such key.
    pub const fn new(mac: &'static str, other: &'static str) -> Self {
        let with = With::Command;
        Self { mac, other, with }
    }

    /// With Control everywhere.
    pub const fn control(mac: &'static str, other: &'static str) -> Self {
        let with = With::Control;
        Self { mac, other, with }
    }

    /// Without Command or Control.
    pub const fn alone(key: &'static str) -> Self {
        Self {
            with: With::Nothing,
            ..Self::same(key)
        }
    }

    pub fn written(self, keyboard: Keyboard) -> SharedString {
        match keyboard {
            _ if self.with == With::Nothing => self.mac.into(),
            Keyboard::Mac if self.with == With::Control => format!("⌃{}", self.mac).into(),
            Keyboard::Mac => format!("⌘{}", self.mac).into(),
            Keyboard::Other => format!("Ctrl+{}", self.other).into(),
        }
    }

    /// As it stands at the end of a row.
    pub fn badge(self, keyboard: Keyboard, line: Pixels, theme: &Theme) -> Div {
        div()
            .px_1()
            .py(px(2.))
            .rounded(radius::MD)
            .bg(theme.colors.surface3.alpha(0.5))
            .text_size(theme.font_sizes.sm)
            .line_height(line)
            .text_color(theme.colors.foreground_muted)
            .child(self.written(keyboard))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_writes_the_keys_as_the_system_does() {
        let search = Shortcut::same("K");
        assert_eq!(search.written(Keyboard::Mac), "⌘K");
        assert_eq!(search.written(Keyboard::Other), "Ctrl+K");
        let terminal = Shortcut::control("⇧`", "Shift+`");
        assert_eq!(terminal.written(Keyboard::Mac), "⌃⇧`");
        assert_eq!(terminal.written(Keyboard::Other), "Ctrl+Shift+`");
        assert_eq!(Shortcut::alone("Esc").written(Keyboard::Mac), "Esc");
    }
}
