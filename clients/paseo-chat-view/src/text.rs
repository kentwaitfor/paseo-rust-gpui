//! How text without Markdown looks, such as what the user wrote.

use gpui::{App, Pixels};
use paseo_ui::content::Lettering;
use paseo_ui::theme::ActiveTheme;

/// What a line of text in a message takes.
pub(crate) fn line_height(size: Pixels) -> Pixels {
    (size * 1.4).round()
}

/// In a message.
pub(crate) fn of_message(cx: &App) -> Lettering {
    let theme = cx.theme();
    let size = theme.font_sizes.content;
    Lettering {
        size,
        line_height: line_height(size),
        color: theme.colors.foreground,
    }
}
