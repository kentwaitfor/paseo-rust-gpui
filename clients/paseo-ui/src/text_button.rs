//! Buttons with a text, as at the end of a form.

use gpui::prelude::*;
use gpui::{App, FontWeight, Pixels, Role, SharedString, Window, div, px};

use crate::button;
use crate::control::{Control, PALE, Ring};
use crate::font::lines;
use crate::form;
use crate::icon::Icon;
use crate::layout::Sizing;
use crate::names::{Name, Named};
use crate::theme::{ActiveTheme, icon, radius};
use crate::tight::tight;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Look {
    /// What a form is for.
    Main,
    /// Everything else.
    Second,
}

/// Of all but the small ones.
pub fn height(sizing: Sizing) -> Pixels {
    form::height(sizing)
}

/// A button on a dialog or a sheet.
pub struct TextButton {
    name: Name,
    label: SharedString,
    icon: Option<Icon>,
    look: Look,
    is_disabled: bool,
    is_small: bool,
}

impl TextButton {
    pub fn new(name: Name, label: impl Into<SharedString>, look: Look) -> Self {
        Self {
            name,
            label: label.into(),
            icon: None,
            look,
            is_disabled: false,
            is_small: false,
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

    /// For a row or a small box.
    #[must_use]
    pub const fn small(mut self) -> Self {
        self.is_small = true;
        self
    }

    pub fn draw(self, sizing: Sizing, window: &Window, cx: &App) -> Control {
        let Self {
            name,
            label,
            icon,
            look,
            is_disabled,
            is_small,
        } = self;
        let theme = cx.theme();
        let (back, front) = match look {
            Look::Main => (theme.colors.accent, theme.colors.accent_foreground),
            Look::Second => (theme.colors.surface3, theme.colors.foreground),
        };
        // A browser fades the button as a whole. GPUI would fade the letters once more than what is behind them.
        let (back, front) = match is_disabled {
            true => (back.alpha(PALE), front.over(theme.colors.surface0, PALE)),
            false => (back, front),
        };
        // The room at the sides is with the border, which has no color.
        let (line, small_line) = lines(window);
        let (size, line, height, padding, glyph) = match (is_small, sizing) {
            (true, _) => {
                let height = button::Look::Small.height(sizing);
                (theme.font_sizes.sm, small_line, height, px(13.), icon::XS)
            }
            (false, Sizing::Pointer) => (
                theme.font_sizes.base,
                line,
                height(sizing),
                px(17.),
                icon::SM,
            ),
            (false, Sizing::Touch) => (
                theme.font_sizes.base,
                line,
                height(sizing),
                px(25.),
                icon::SM,
            ),
        };
        let button = div()
            .named(name.clone())
            .role(Role::Button)
            .aria_label(label.clone())
            .h(height)
            .px(padding)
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
            .when(!is_disabled, |button| {
                button.active(|style| style.opacity(0.85))
            })
            .children(icon.map(|icon| icon.draw(glyph, sizing).text_color(front)))
            .child(tight(label));
        Control::new(name, button, Ring::Around(radius::FULL)).inert(is_disabled)
    }
}
