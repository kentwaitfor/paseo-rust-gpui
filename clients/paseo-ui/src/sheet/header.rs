//! What Paseo has at the top of most sheets and dialogs.

use gpui::prelude::*;
use gpui::{App, Div, FontWeight, SharedString, Window, div, px};

use crate::button::{Place, icon_button};
use crate::color::Color;
use crate::control::{Press, Tooltip};
use crate::floating::Side;
use crate::font::lines;
use crate::icon::Icon;
use crate::layout::Sizing;
use crate::names::{self, Name};
use crate::theme::{ActiveTheme, icon};

/// The title, with the button that closes the sheet, and the one that goes `back` to what was in it
/// before. There can be more below it.
pub(crate) fn header(
    title: SharedString,
    back: Option<Press>,
    close: Press,
    sizing: Sizing,
    window: &Window,
    cx: &App,
) -> Div {
    let close = (names::SHEET_CLOSE, close);
    header_with(None, title, back, close, sizing, window, cx)
}

/// It begins with an icon, and its button to close has a name of its own.
pub(super) fn header_with(
    icon: Option<(Icon, Color)>,
    title: SharedString,
    back: Option<Press>,
    (close_name, close): (Name, Press),
    sizing: Sizing,
    window: &Window,
    cx: &App,
) -> Div {
    let theme = cx.theme();
    // Their icons are where the content begins and ends, so the buttons go beyond that.
    let hang = -(Place::Sheet.size(sizing) - Place::Sheet.glyph(sizing)) / 2.;
    let named = (close_name, "Close");
    let muted = theme.colors.foreground_muted;
    let close = icon_button(named, Icon::X, muted, Place::Sheet, sizing, theme)
        .tooltip(Tooltip::new("Close", Side::Bottom))
        .on_click(close);
    let back = back.map(|back| {
        let named = (names::SHEET_BACK, "Back");
        let button = icon_button(named, Icon::ArrowLeft, muted, Place::Sheet, sizing, theme);
        let button = button.tooltip(Tooltip::new("Back", Side::Bottom));
        let button = button.on_click(back);
        div().flex_none().my(hang).ml(hang).child(button)
    });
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
        .children(icon.map(|(icon, color)| icon.draw(icon::MD, sizing).text_color(color)))
        .children(back)
        .child(title)
        .child(div().flex_none().my(hang).mr(hang).child(close));
    div()
        .flex_none()
        .border_b_1()
        .border_color(theme.colors.border)
        .child(row)
}
