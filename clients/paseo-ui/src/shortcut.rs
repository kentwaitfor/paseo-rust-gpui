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

/// A key that does something, mostly together with others.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Shortcut {
    mac: &'static str,
    other: &'static str,
    with: With,
    has_shift: bool,
}

/// What is held on a Mac. Other keyboards have Control for the first.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum With {
    Command,
    Control,
    Alt,
    Nothing,
}

impl Shortcut {
    pub const fn same(key: &'static str) -> Self {
        Self::new(key, key)
    }

    /// With Command, or with Control where there is no such key.
    pub const fn new(mac: &'static str, other: &'static str) -> Self {
        let with = With::Command;
        Self {
            mac,
            other,
            with,
            has_shift: false,
        }
    }

    /// With Control everywhere.
    pub const fn control(mac: &'static str, other: &'static str) -> Self {
        let with = With::Control;
        Self {
            mac,
            other,
            with,
            has_shift: false,
        }
    }

    /// Without Command or Control.
    pub const fn alone(key: &'static str) -> Self {
        Self {
            with: With::Nothing,
            ..Self::same(key)
        }
    }

    pub const fn shifted(self) -> Self {
        Self {
            has_shift: true,
            ..self
        }
    }

    pub const fn alt(key: &'static str) -> Self {
        Self {
            with: With::Alt,
            ..Self::same(key)
        }
    }

    pub fn written(self, keyboard: Keyboard) -> SharedString {
        let (shift, key) = match keyboard {
            Keyboard::Mac => ("⇧", self.mac),
            Keyboard::Other => ("Shift+", self.other),
        };
        let shift = if self.has_shift { shift } else { "" };
        let held = match (self.with, keyboard) {
            (With::Nothing, _) => "",
            (With::Command, Keyboard::Mac) => "⌘",
            (With::Control, Keyboard::Mac) => "⌃",
            (With::Alt, Keyboard::Mac) => "⌥",
            (With::Alt, Keyboard::Other) => "Alt+",
            (_, Keyboard::Other) => "Ctrl+",
        };
        match keyboard {
            // Apple's order is Control, Alt, Shift, Command.
            Keyboard::Mac if self.with == With::Command => format!("{shift}{held}{key}").into(),
            Keyboard::Mac => format!("{held}{shift}{key}").into(),
            Keyboard::Other => format!("{held}{shift}{key}").into(),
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
        let terminal = Shortcut::control("⇧`", "Shift+`");
        assert_eq!(terminal.written(Keyboard::Mac), "⌃⇧`");
        assert_eq!(terminal.written(Keyboard::Other), "Ctrl+Shift+`");
        assert_eq!(Shortcut::alone("Esc").written(Keyboard::Mac), "Esc");
        let tab = Shortcut::alt("T").shifted();
        assert_eq!(tab.written(Keyboard::Mac), "⌥⇧T");
        assert_eq!(tab.written(Keyboard::Other), "Alt+Shift+T");
        let mode = Shortcut::alone("Tab").shifted();
        assert_eq!(mode.written(Keyboard::Mac), "⇧Tab");
        assert_eq!(mode.written(Keyboard::Other), "Shift+Tab");
        let level = Shortcut::same("/").shifted();
        assert_eq!(level.written(Keyboard::Mac), "⇧⌘/");
        assert_eq!(level.written(Keyboard::Other), "Ctrl+Shift+/");
    }
}
