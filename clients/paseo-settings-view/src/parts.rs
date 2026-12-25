//! What every page is made of.

use gpui::prelude::*;
use gpui::{Div, Pixels, SharedString, Window, div, px};
use paseo_ui::font::line_height;
use paseo_ui::names::Named;
use paseo_ui::theme::{Theme, radius};

use crate::names;

/// The height of a line that asks for none, measured in a browser on a Mac.
pub(crate) fn line(size: Pixels, window: &Window) -> Pixels {
    let measured = [(12., 15.), (14., 17.), (16., 18.), (26., 30.)];
    let known = measured.iter().find(|(known, _)| px(*known) == size);
    known.map_or_else(|| line_height(size, window), |(_, line)| px(*line))
}

/// Some choices that belong together, under a title.
pub(crate) fn section(
    title: &'static str,
    content: impl IntoElement,
    theme: &Theme,
    window: &Window,
) -> Div {
    let size = theme.font_sizes.sm;
    div()
        .mb_6()
        .child(
            div().flex().mb_3().ml_1().child(
                div()
                    .named(names::text(title))
                    .text_size(size)
                    .line_height(line(size, window))
                    .text_color(theme.colors.foreground_muted)
                    .child(SharedString::from(title)),
            ),
        )
        .child(content)
}

pub(crate) fn card(theme: &Theme) -> Div {
    div()
        .bg(theme.colors.surface1)
        .rounded(radius::LG)
        .border_1()
        .border_color(theme.colors.border)
}
