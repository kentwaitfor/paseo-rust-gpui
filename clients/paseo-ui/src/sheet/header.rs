//! What Paseo has at the top of most sheets and dialogs.

use gpui::prelude::*;
use gpui::{App, Div, FontWeight, SharedString, Window, div, px};

use crate::button::{Place, icon_button};
use crate::control::{Press, Tooltip};
use crate::floating::Side;
use crate::font::lines;
use crate::icon::Icon;
use crate::layout::Sizing;
use crate::names;
use crate::theme::{ActiveTheme, icon};

/// The title, with the button that closes the sheet. There can be more below it.
pub(crate) fn header(
    title: SharedString,
    close: Press,
    sizing: Sizing,
    window: &Window,
    cx: &App,
) -> Div {
    header_with(None, title, close, sizing, window, cx)
}

/// It begins with an icon.
pub(super) fn header_with(
    icon: Option<Icon>,
    title: SharedString,
    close: Press,
    sizing: Sizing,
    window: &Window,
    cx: &App,
) -> Div {
    let theme = cx.theme();
    // Its icon is where the content ends, so the button goes beyond that.
    let hang = -(Place::Sheet.size(sizing) - Place::Sheet.glyph(sizing)) / 2.;
    let named = (names::SHEET_CLOSE, "Close");
    let muted = theme.colors.foreground_muted;
    let close = icon_button(named, Icon::X, muted, Place::Sheet, sizing, theme)
        .tooltip(Tooltip::new("Close", Side::Bottom))
        .on_click(close);
    let title = div()
        .flex_1()
        .min_w_0()
        .truncate()
        .text_size(theme.font_sizes.base)
        .line_height(lines(window).0)
        .font_weight(FontWeight::MEDIUM)
        .text_color(theme.colors.foreground)
        .child(title);
    let row = div()
        .h(px(64.))
        .px_6()
        .flex()
        .items_center()
        .gap_2()
        .children(icon.map(|icon| icon.draw(icon::MD, sizing).text_color(muted)))
        .child(title)
        .child(div().flex_none().my(hang).mr(hang).child(close));
    div()
        .flex_none()
        .border_b_1()
        .border_color(theme.colors.border)
        .child(row)
}
