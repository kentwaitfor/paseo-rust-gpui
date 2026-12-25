//! Buttons with a text, as at the end of a form.

use gpui::prelude::*;
use gpui::{App, FontWeight, Role, SharedString, Window, div, px};

use crate::control::{Control, Ring};
use crate::font::lines;
use crate::form;
use crate::icon::Icon;
use crate::layout::Sizing;
use crate::names::{Name, Named};
use crate::theme::{ActiveTheme, icon, radius};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Look {
    /// What a form is for.
    Main,
    /// Everything else.
    Second,
}

pub fn text_button(
    name: Name,
    label: impl Into<SharedString>,
    icon: Option<Icon>,
    look: Look,
    sizing: Sizing,
    window: &Window,
    cx: &App,
) -> Control {
    let theme = cx.theme();
    let (back, front) = match look {
        Look::Main => (theme.colors.accent, theme.colors.accent_foreground),
        Look::Second => (theme.colors.surface3, theme.colors.foreground),
    };
    let label = label.into();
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
        .text_size(size)
        .line_height(lines(window).0)
        .font_weight(FontWeight::MEDIUM)
        .text_color(front)
        .active(|style| style.opacity(0.85))
        .children(icon.map(|icon| icon.draw(icon::MD, sizing).text_color(front)))
        .child(label);
    Control::new(name, button, Ring::Around(radius::FULL))
}
