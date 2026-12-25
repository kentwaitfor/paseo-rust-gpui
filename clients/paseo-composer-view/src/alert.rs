//! What went wrong.

use gpui::prelude::*;
use gpui::{App, Div, Role, SharedString, Stateful, Window, div};
use paseo_ui::font::line_height;
use paseo_ui::icon::Icon;
use paseo_ui::layout::Sizing;
use paseo_ui::names::Named;
use paseo_ui::theme::{ActiveTheme, icon, radius};

use crate::names;

pub(crate) fn error(what: SharedString, window: &Window, cx: &App) -> Stateful<Div> {
    let theme = cx.theme();
    let color = theme.colors.destructive;
    let size = theme.font_sizes.base;
    let icon = Icon::CircleX.draw(icon::SM, Sizing::Pointer);
    div()
        .named(names::ERROR)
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
