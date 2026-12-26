//! Buttons with a text, as at the end of a form.

use gpui::prelude::*;
use gpui::{App, FontWeight, Pixels, Role, SharedString, Window, div, px};

use crate::button;
use crate::color::Color;
use crate::control::{Control, PALE, Ring};
use crate::font::lines;
use crate::form;
use crate::icon::Icon;
use crate::layout::Sizing;
use crate::loader::spinner_of;
use crate::names::{Name, Named};
use crate::shortcut::badge;
use crate::theme::{ActiveTheme, icon, radius};
use crate::tight::tight;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Look {
    /// What a form is for.
    Main,
    /// Everything else.
    Second,
    /// What can't be undone.
    Danger,
    /// With a line around it.
    Outlined,
    /// As `Bare`, with a line around it.
    Faint,
    /// Its text alone.
    Bare,
}

/// Of all but the small ones.
pub fn height(sizing: Sizing) -> Pixels {
    form::height(sizing)
}

/// Of what turns in a button without an icon.
const SPINNER: Pixels = px(20.);

/// A button on a dialog or a sheet.
pub struct TextButton {
    name: Name,
    label: SharedString,
    spoken: Option<SharedString>,
    /// Without a size of its own, it has the one of the look.
    icon: Option<(Icon, Option<Pixels>)>,
    look: Look,
    color: Option<Color>,
    is_disabled: bool,
    is_running: bool,
    shows_label: bool,
    is_small: bool,
    keys: Option<SharedString>,
}

impl TextButton {
    pub fn new(name: Name, label: impl Into<SharedString>, look: Look) -> Self {
        Self {
            name,
            label: label.into(),
            spoken: None,
            icon: None,
            look,
            color: None,
            is_disabled: false,
            is_running: false,
            shows_label: true,
            is_small: false,
            keys: None,
        }
    }

    /// Only the icon is to see. A screen reader says the label.
    pub fn of_icon(name: Name, label: impl Into<SharedString>, icon: Icon) -> Self {
        Self {
            shows_label: false,
            ..Self::new(name, label, Look::Bare).icon(icon)
        }
    }

    /// What a screen reader says instead of the label.
    #[must_use]
    pub fn spoken(mut self, spoken: impl Into<SharedString>) -> Self {
        self.spoken = Some(spoken.into());
        self
    }

    #[must_use]
    pub const fn icon(mut self, icon: Icon) -> Self {
        self.icon = Some((icon, None));
        self
    }

    #[must_use]
    pub const fn icon_of(mut self, icon: Icon, size: Pixels) -> Self {
        self.icon = Some((icon, Some(size)));
        self
    }

    /// Of the text and the icon, in place of the usual one.
    #[must_use]
    pub const fn color(mut self, color: Color) -> Self {
        self.color = Some(color);
        self
    }

    /// Writes these keys after the label. They do the same.
    #[must_use]
    pub fn keys(mut self, keys: impl Into<SharedString>) -> Self {
        self.keys = Some(keys.into());
        self
    }

    /// It is pale, and a press does nothing.
    #[must_use]
    pub const fn disabled(mut self, is_disabled: bool) -> Self {
        self.is_disabled = is_disabled;
        self
    }

    /// For a row or a small box.
    #[must_use]
    pub const fn small(mut self) -> Self {
        self.is_small = true;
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
            spoken,
            icon,
            look,
            color,
            is_disabled,
            is_running,
            shows_label,
            is_small,
            keys,
        } = self;
        let is_disabled = is_disabled || is_running;
        let theme = cx.theme();
        let colors = &theme.colors;
        let (back, front) = match look {
            Look::Main => (colors.accent, colors.accent_foreground),
            Look::Second => (colors.surface3, colors.foreground),
            Look::Danger => (colors.destructive, colors.destructive_foreground),
            Look::Outlined => (Color::TRANSPARENT, colors.foreground),
            Look::Bare | Look::Faint => (Color::TRANSPARENT, colors.foreground_muted),
        };
        let front = color.unwrap_or(front);
        let hovered =
            (matches!(look, Look::Bare | Look::Faint) && !is_disabled).then_some(colors.foreground);
        // A browser fades the button as a whole. GPUI would fade the letters once more than what is behind them.
        let (back, front) = match is_disabled {
            true if back == Color::TRANSPARENT => (back, front.over(theme.colors.surface0, PALE)),
            true => (back.alpha(PALE), front.over(theme.colors.surface0, PALE)),
            false => (back, front),
        };
        let (line, small_line) = lines(window);
        let usual = match look {
            Look::Outlined | Look::Faint | Look::Bare => icon::SM,
            Look::Main | Look::Second | Look::Danger => icon::MD,
        };
        // The width of the border comes on top of the room at the sides.
        let (size, line, height, room, glyph) = match (is_small, sizing) {
            (true, _) => {
                let height = button::Look::Small.height(sizing);
                (theme.font_sizes.sm, small_line, height, px(12.), icon::XS)
            }
            (false, Sizing::Pointer) => {
                let size = theme.font_sizes.base;
                (size, line, height(sizing), px(16.), usual)
            }
            (false, Sizing::Touch) => {
                let size = theme.font_sizes.base;
                (size, line, height(sizing), px(24.), usual)
            }
        };
        let button = div()
            .named(name.clone())
            .role(Role::Button)
            .aria_label(spoken.unwrap_or_else(|| label.clone()))
            .h(height)
            .map(|button| match shows_label {
                true => button.px(room),
                false => button.w(height),
            })
            .flex()
            .items_center()
            .justify_center()
            .gap_2()
            .rounded(radius::FULL)
            .bg(back)
            .text_size(size)
            .line_height(line)
            .font_weight(FontWeight::MEDIUM)
            .text_color(front)
            // The others have one that nobody sees.
            .border_1()
            .border_color(match look {
                Look::Outlined | Look::Faint => colors.border_accent,
                _ => Color::TRANSPARENT,
            })
            .when_some(hovered, |button, color| {
                button.hover(move |style| style.text_color(color))
            })
            .when(!is_disabled, |button| {
                button.active(|style| style.opacity(0.85))
            })
            .map(|button| match (is_running, icon) {
                (true, icon) => {
                    let size = icon.map_or(SPINNER, |(_, size)| size.unwrap_or(glyph));
                    button.child(spinner_of(Name::of(name.as_str(), "spinner"), size, front))
                }
                (false, Some((icon, size))) => {
                    let icon = icon.draw(size.unwrap_or(glyph), sizing);
                    button.child(icon.text_color(front))
                }
                (false, None) => button,
            })
            .children(shows_label.then(|| tight(label)))
            .children(keys.map(|keys| {
                let badge = badge(keys, lines(window).0, theme);
                match look {
                    Look::Main | Look::Danger => badge.bg(front.alpha(0.2)).text_color(front),
                    Look::Second | Look::Outlined | Look::Bare | Look::Faint => badge,
                }
            }));
        Control::new(name, button, Ring::Around(radius::FULL)).inert(is_disabled)
    }
}
