//! What Paseo has at the top of most sheets and dialogs.

use gpui::prelude::*;
use gpui::{App, Div, FontWeight, Pixels, SharedString, Window, div, px};

use crate::button::{Place, icon_button};
use crate::color::Color;
use crate::control::{Control, Press, Tooltip};
use crate::floating::Side;
use crate::font::lines;
use crate::icon::Icon;
use crate::layout::Sizing;
use crate::logo::logo;
use crate::names::{self, Name, Named};
use crate::theme::{ActiveTheme, Theme, icon};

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
    let words = Heading {
        title,
        ..Heading::default()
    };
    let back = back.map(|back| ("Back", back));
    let close = Some((names::SHEET_CLOSE, close));
    heading(words, back, close, sizing, window, cx)
}

/// What a header says.
#[derive(Default)]
pub(super) struct Heading {
    /// Before the title.
    pub(super) icon: Option<(Icon, Color)>,
    /// Whether it begins with Paseo's.
    pub(super) has_logo: bool,
    pub(super) title: SharedString,
    /// Below the title.
    pub(super) subtitle: Option<SharedString>,
    /// Before the button that closes the sheet.
    pub(super) actions: Vec<Control>,
}

/// How far a button goes beyond where the content begins or ends, because its icon is there.
fn hang(sizing: Sizing) -> Pixels {
    -(Place::Sheet.size(sizing) - Place::Sheet.glyph(sizing)) / 2.
}

pub(super) fn close_button((name, close): (Name, Press), sizing: Sizing, theme: &Theme) -> Control {
    let named = (name, "Close");
    let muted = theme.colors.foreground_muted;
    icon_button(named, Icon::X, muted, Place::Sheet, sizing, theme)
        .tooltip(Tooltip::new("Close", Side::Bottom))
        .on_click(close)
}

pub(super) fn heading(
    words: Heading,
    back: Option<(&'static str, Press)>,
    close: Option<(Name, Press)>,
    sizing: Sizing,
    window: &Window,
    cx: &App,
) -> Div {
    let theme = cx.theme();
    let Heading {
        icon,
        has_logo,
        title,
        subtitle,
        actions,
    } = words;
    let (hang, muted) = (hang(sizing), theme.colors.foreground_muted);
    let close = close.map(|close| close_button(close, sizing, theme));
    let back = back.map(|(label, back)| {
        let named = (names::SHEET_BACK, label);
        let button = icon_button(named, Icon::ArrowLeft, muted, Place::Sheet, sizing, theme);
        let button = button.tooltip(Tooltip::new(label, Side::Bottom));
        let button = button.on_click(back);
        div().flex_none().my(hang).ml(hang).child(button)
    });
    let title = div()
        .truncate()
        .text_size(theme.font_sizes.base)
        .line_height(lines(window).0)
        .font_weight(FontWeight::MEDIUM)
        .text_color(theme.colors.foreground)
        .child(title);
    let small = theme.font_sizes.sm;
    let has_subtitle = subtitle.is_some();
    let subtitle = subtitle.map(|subtitle| {
        div()
            .named(names::SHEET_SUBTITLE)
            .truncate()
            .text_size(small)
            .line_height(lines(window).1)
            .text_color(muted)
            .child(subtitle)
    });
    let title = div()
        .flex_1()
        .min_w_0()
        .flex()
        .flex_col()
        .gap_1()
        .child(title)
        .children(subtitle);
    let row = div()
        .map(|row| match has_subtitle {
            true => row.py_4(),
            false => row.h(px(64.)),
        })
        .px_6()
        .flex()
        .items_center()
        .gap_2()
        .children(back)
        .children(icon.map(|(icon, color)| icon.draw(icon::MD, sizing).text_color(color)))
        .children(has_logo.then(|| logo(px(20.), theme)))
        .child(title)
        .child(
            div()
                .flex_none()
                .my(hang)
                .mr(hang)
                .flex()
                .items_center()
                .gap_2()
                .children(actions)
                .children(close),
        );
    div()
        .flex_none()
        .border_b_1()
        .border_color(theme.colors.border)
        .child(row)
}
