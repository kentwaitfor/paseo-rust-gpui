//! Buttons with a text, as at the end of a form.

use gpui::prelude::*;
use gpui::{App, FontWeight, Pixels, Role, SharedString, Window, div, px};

use crate::color::Color;
use crate::control::{Control, PALE, Ring};
use crate::font::lines;
use crate::form;
use crate::icon::Icon;
use crate::layout::Sizing;
use crate::loader::spinner_of;
use crate::names::{Name, Named};
use crate::theme::{ActiveTheme, icon, radius};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Look {
    /// What a form is for.
    Main,
    /// Everything else.
    Second,
    /// Only a line around it.
    Outline,
    /// Its text alone.
    Bare,
}

/// Of what turns in a button without an icon.
const SPINNER: Pixels = px(20.);

/// A button on a dialog or a sheet.
pub struct TextButton {
    name: Name,
    label: SharedString,
    icon: Option<Icon>,
    look: Look,
    is_disabled: bool,
    is_running: bool,
}

impl TextButton {
    pub fn new(name: Name, label: impl Into<SharedString>, look: Look) -> Self {
        Self {
            name,
            label: label.into(),
            icon: None,
            look,
            is_disabled: false,
            is_running: false,
        }
    }

    #[must_use]
    pub const fn icon(mut self, icon: Icon) -> Self {
        self.icon = Some(icon);
        self
    }

    /// It is pale, and a press does nothing.
    #[must_use]
    pub const fn disabled(mut self, is_disabled: bool) -> Self {
        self.is_disabled = is_disabled;
        self
    }

    /// Something turns in it until what it began is done. Meanwhile it is disabled.
    #[must_use]
    pub const fn running(mut self, is_running: bool) -> Self {
        self.is_running = is_running;
        self
    }

    pub fn draw(self, sizing: Sizing, window: &Window, cx: &App) -> Control {
        let Self {
            name,
            label,
            icon,
            look,
            is_disabled,
            is_running,
        } = self;
        let is_disabled = is_disabled || is_running;
        let theme = cx.theme();
        let (back, front) = match look {
            Look::Main => (theme.colors.accent, theme.colors.accent_foreground),
            Look::Second => (theme.colors.surface3, theme.colors.foreground),
            Look::Outline => (Color::TRANSPARENT, theme.colors.foreground),
            Look::Bare => (Color::TRANSPARENT, theme.colors.foreground_muted),
        };
        let hovered = (look == Look::Bare && !is_disabled).then_some(theme.colors.foreground);
        // A browser fades the button as a whole. GPUI would fade the letters once more than what is behind them.
        let (back, front) = match is_disabled {
            true if back == Color::TRANSPARENT => (back, front.over(theme.colors.surface0, PALE)),
            true => (back.alpha(PALE), front.over(theme.colors.surface0, PALE)),
            false => (back, front),
        };
        let line = (look == Look::Outline).then(|| match is_disabled {
            true => theme.colors.border_accent.alpha(PALE),
            false => theme.colors.border_accent,
        });
        let size = theme.font_sizes.base;
        let button = div()
            .named(name.clone())
            .role(Role::Button)
            .aria_label(label.clone())
            .h(form::height(sizing))
            .px(match sizing {
                Sizing::Pointer => px(16.),
                Sizing::Touch => px(24.),
            })
            .flex()
            .items_center()
            .justify_center()
            .gap_2()
            .rounded(radius::FULL)
            .bg(back)
            .when_some(line, |button, line| button.border_1().border_color(line))
            .text_size(size)
            .line_height(lines(window).0)
            .font_weight(FontWeight::MEDIUM)
            .text_color(front)
            .when_some(hovered, |button, color| {
                button.hover(move |style| style.text_color(color))
            })
            .when(!is_disabled, |button| {
                button.active(|style| style.opacity(0.85))
            })
            .map(|button| match (is_running, icon) {
                (true, icon) => {
                    let size = icon.map_or(SPINNER, |_| icon::MD);
                    button.child(spinner_of(Name::of(name.as_str(), "spinner"), size, front))
                }
                (false, Some(icon)) => button.child(icon.draw(icon::MD, sizing).text_color(front)),
                (false, None) => button,
            })
            .child(label);
        Control::new(name, button, Ring::Around(radius::FULL)).inert(is_disabled)
    }
}
