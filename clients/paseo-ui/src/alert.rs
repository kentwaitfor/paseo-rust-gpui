//! What went wrong.

use crate::font::line_height;
use crate::icon::Icon;
use crate::layout::Sizing;
use crate::names::{Name, Named};
use crate::theme::{ActiveTheme, icon, radius};
use gpui::prelude::*;
use gpui::{App, Div, Role, SharedString, Stateful, Window, div};

pub fn error(
    name: Name,
    what: impl Into<SharedString>,
    window: &Window,
    cx: &App,
) -> Stateful<Div> {
    let what = what.into();
    let theme = cx.theme();
    let color = theme.colors.destructive;
    let size = theme.font_sizes.base;
    let icon = Icon::CircleX.draw(icon::SM, Sizing::Pointer);
    div()
        .named(name)
        .role(Role::Alert)
        .aria_label(what.clone())
        .flex_none()
        .py_3()
        .px_4()
        .rounded(radius::XL2)
        .border_1()
        .border_color(color.alpha(0.5))
        .flex()
        .items_center()
        .gap_3()
        .child(icon.text_color(color))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .text_size(size)
                .line_height(line_height(size, window))
                .text_color(theme.colors.foreground_muted)
                .child(what),
        )
}
