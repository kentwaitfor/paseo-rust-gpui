//! What Paseo has at the top of most sheets and dialogs.

use gpui::prelude::*;
use gpui::{AnyElement, App, Div, Entity, FontWeight, Pixels, SharedString, Window, div, px};

use crate::button::{Place, button_around, icon_button};
use crate::color::Color;
use crate::control::{Control, Press, Tooltip};
use crate::floating::Side;
use crate::font::lines;
use crate::icon::Icon;
use crate::layout::Sizing;
use crate::loader::spinner_of;
use crate::logo::logo;
use crate::names::{self, Name, Named};
use crate::pointer::sizing;
use crate::text_field::TextField;
use crate::theme::{ActiveTheme, Theme, icon};

/// A button beside the one that closes a sheet.
pub struct Action {
    pub name: Name,
    pub icon: Icon,
    pub label: &'static str,
    /// Something turns in it, and a press does nothing.
    pub is_running: bool,
    pub press: Press,
}

impl Action {
    pub fn draw(self, sizing: Sizing, cx: &App) -> Control {
        let theme = cx.theme();
        let muted = theme.colors.foreground_muted;
        let Self {
            name,
            icon,
            label,
            is_running,
            press,
        } = self;
        let place = Place::Sheet;
        let button = if is_running {
            let ring = spinner_of(
                Name::of(name.as_str(), "spinner"),
                place.glyph(sizing),
                muted,
            );
            button_around((name, label), ring, place, sizing, theme).disabled(true)
        } else {
            icon_button((name, label), icon, muted, place, sizing, theme)
        };
        button
            .tooltip(Tooltip::new(label, Side::Bottom))
            .on_click(press)
    }
}

/// The title, with the button that closes the sheet. There can be more below it.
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

/// A field to search in, below the title.
pub(crate) fn search_row(field: Entity<TextField>, window: &Window, cx: &App) -> Div {
    let above = px(8.);
    let row = search_field(field, icon::MD, above, window, cx);
    // GPUI rounds the line of the field to whole points.
    let height = lines(window).0 + above * 2.;
    div().px_6().pb_3().child(row.h(height))
}

/// The icon and the text of a search.
pub(crate) fn search_field(
    field: Entity<TextField>,
    glyph: Pixels,
    above: Pixels,
    window: &Window,
    cx: &App,
) -> Div {
    let theme = cx.theme();
    div()
        .flex()
        .items_center()
        .gap_2()
        .child(
            Icon::Search
                .draw(glyph, sizing(window, cx))
                .text_color(theme.colors.foreground_muted),
        )
        .child(
            div()
                .flex_1()
                .min_w_0()
                .py(above)
                .text_size(theme.font_sizes.base)
                .line_height(lines(window).0)
                .text_color(theme.colors.foreground)
                .child(field),
        )
}

/// Of one with a single line.
pub(super) const HEADER_HEIGHT: Pixels = px(64.);

/// What a header says and has.
#[derive(Default)]
pub(super) struct Heading {
    /// Before the title.
    pub(super) icon: Option<(Icon, Color)>,
    /// Another drawing there, which is as large.
    pub(super) mark: Option<AnyElement>,
    /// Whether it begins with Paseo's.
    pub(super) has_logo: bool,
    pub(super) title: SharedString,
    /// Below the title.
    pub(super) subtitle: Option<AnyElement>,
    /// Before the button that closes the sheet.
    pub(super) actions: Vec<AnyElement>,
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

/// A line of text below the title.
pub fn subtitle(text: impl Into<SharedString>, window: &Window, cx: &App) -> AnyElement {
    small_lines(text.into(), window, cx)
        .named(names::SHEET_SUBTITLE)
        .truncate()
        .into_any_element()
}

pub(super) fn small_lines(text: SharedString, window: &Window, cx: &App) -> Div {
    let theme = cx.theme();
    div()
        .text_size(theme.font_sizes.sm)
        .line_height(lines(window).1)
        .text_color(theme.colors.foreground_muted)
        .child(text)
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
        mark,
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
    let title = div()
        .flex_1()
        .min_w_0()
        .flex()
        .flex_col()
        .gap_1()
        .child(title)
        .children(subtitle);
    let buttons = div()
        .flex_none()
        .my(hang)
        .mr(hang)
        .flex()
        .items_center()
        .gap_2()
        .children(actions)
        .children(close);
    let row = div()
        .min_h(HEADER_HEIGHT)
        .px_6()
        .py_4()
        .flex()
        .items_center()
        .gap_2()
        .children(back)
        .children(icon.map(|(icon, color)| icon.draw(icon::MD, sizing).text_color(color)))
        .children(mark)
        .children(has_logo.then(|| logo(px(20.), theme)))
        .child(title)
        .child(buttons);
    div()
        .flex_none()
        .border_b_1()
        .border_color(theme.colors.border)
        .child(row)
}
