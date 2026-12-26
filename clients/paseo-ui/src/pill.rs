//! The round buttons that float in a row above the message box.

use gpui::prelude::*;
use gpui::{App, Div, Pixels, Role, SharedString, Stateful, Window, div, px};

use crate::font::lines;
use crate::names::{Name, Named};
use crate::theme::{ActiveTheme, radius};

/// Of the line around it.
pub const RADIUS: Pixels = radius::XL2;
pub const HEIGHT: Pixels = px(32.);

/// Between the row and the message box.
pub const fn below(is_compact: bool) -> Pixels {
    if is_compact { px(8.) } else { px(10.) }
}

/// Without anything in it. `is_open` says whether what belongs to it is open.
pub fn pill(
    (name, label): (Name, impl Into<SharedString>),
    is_open: bool,
    window: &Window,
    cx: &App,
) -> Stateful<Div> {
    let theme = cx.theme();
    let colors = &theme.colors;
    let raised = colors.surface2;
    let button = div()
        .named(name)
        .role(Role::Button)
        .aria_label(label.into())
        .occlude()
        .flex()
        .flex_none()
        .items_center()
        .gap_2()
        .min_h(HEIGHT)
        .px_3()
        .py_1()
        .rounded(RADIUS)
        .border_1()
        .border_color(colors.border_accent)
        .bg(if is_open { raised } else { colors.surface1 })
        .text_size(theme.font_sizes.sm)
        .line_height(lines(window).1)
        .text_color(if is_open {
            colors.foreground
        } else {
            colors.foreground_muted
        });
    button
        .hover(move |button| button.bg(raised))
        .active(move |button| button.bg(raised))
}
