//! The button that shows what is chosen, and opens a menu to choose something else.

use gpui::prelude::*;
use gpui::{AnyElement, App, Role, SharedString, Window, div, px};

use crate::control::{Control, Ring};
use crate::font::lines;
use crate::form;
use crate::icon::Icon;
use crate::layout::Sizing;
use crate::names::{Name, Named};
use crate::theme::{ActiveTheme, icon, radius};

/// `label` is what a screen reader calls it.
pub fn dropdown(
    name: Name,
    label: impl Into<SharedString>,
    chosen: impl Into<SharedString>,
    sizing: Sizing,
    window: &Window,
    cx: &App,
) -> Control {
    dropdown_with(name, label, (None, chosen.into()), sizing, window, cx)
}

/// The same with something before what is chosen.
pub fn dropdown_with(
    name: Name,
    label: impl Into<SharedString>,
    (leading, chosen): (Option<AnyElement>, SharedString),
    sizing: Sizing,
    window: &Window,
    cx: &App,
) -> Control {
    let theme = cx.theme();
    let button = div()
        .named(name.clone())
        .role(Role::Button)
        .aria_label(label)
        .h(form::height(sizing))
        .px(match sizing {
            Sizing::Pointer => px(16.),
            Sizing::Touch => px(24.),
        })
        .flex()
        .items_center()
        .gap_2()
        .rounded(radius::FULL)
        .border_1()
        .border_color(theme.colors.border_accent)
        .text_size(theme.font_sizes.base)
        .line_height(lines(window).0)
        .text_color(theme.colors.foreground)
        .active(|style| style.opacity(0.85))
        .children(leading)
        .child(div().min_w_0().truncate().child(chosen))
        .child(
            // The letters seem to stand lower than they do.
            div().flex_none().relative().top(px(1.)).child(
                Icon::ChevronDown
                    .draw(icon::SM, sizing)
                    .text_color(theme.colors.foreground_muted),
            ),
        );
    Control::new(name, button, Ring::Around(radius::FULL))
}
