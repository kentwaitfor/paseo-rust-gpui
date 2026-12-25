//! The text of messages. Markdown will be drawn here.

use gpui::prelude::*;
use gpui::{AnyElement, App, Pixels, SharedString, Window, div, px};
use paseo_ui::color::Color;
use paseo_ui::theme::ActiveTheme;

/// What a line of text in a message takes.
pub(crate) fn line_height(size: Pixels) -> Pixels {
    (size * 1.4).round()
}

pub(crate) fn plain(text: &str, cx: &App) -> AnyElement {
    let theme = cx.theme();
    let size = theme.font_sizes.content;
    div()
        .w_full()
        .text_size(size)
        .line_height(line_height(size))
        .text_color(theme.colors.foreground)
        .child(SharedString::from(text))
        .into_any_element()
}

/// A text in one of the cards that wait for the user.
pub(crate) fn small(text: &str, color: Color, cx: &App) -> AnyElement {
    let size = cx.theme().font_sizes.base;
    div()
        .w_full()
        .text_size(size)
        .line_height(line_height(size))
        .text_color(color)
        .child(SharedString::from(text))
        .into_any_element()
}

/// How high a plain text gets in this width.
pub(crate) fn plain_height(text: &str, width: Pixels, window: &Window, cx: &App) -> Pixels {
    let size = cx.theme().font_sizes.content;
    let run = window.text_style().to_run(text.len());
    let lines =
        window
            .text_system()
            .shape_text(text.to_owned().into(), size, &[run], Some(width), None);
    lines.map_or(px(0.), |lines| {
        let line = line_height(size);
        lines.iter().map(|part| part.size(line).height).sum()
    })
}

/// What an agent wrote.
pub(crate) fn reply(text: &str, cx: &App) -> AnyElement {
    plain(text, cx)
}
