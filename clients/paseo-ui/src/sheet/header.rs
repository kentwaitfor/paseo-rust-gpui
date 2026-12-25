//! What Paseo has at the top of most sheets and dialogs.

use gpui::prelude::*;
use gpui::{AnyElement, App, Div, Entity, FontWeight, Pixels, SharedString, Window, div, px};

use crate::button::{Place, button_around, icon_button};
use crate::control::{Control, Press, Tooltip};
use crate::floating::Side;
use crate::font::lines;
use crate::icon::Icon;
use crate::layout::Sizing;
use crate::loader::spinner_of;
use crate::names::{self, Name};
use crate::pointer::sizing;
use crate::text_field::TextField;
use crate::theme::{ActiveTheme, icon};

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
    fn draw(self, sizing: Sizing, cx: &App) -> Control {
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

/// What a sheet can have besides its title.
#[derive(Default)]
pub(super) struct Beside {
    pub icon: Option<Icon>,
    /// Goes back to what was in it before.
    pub back: Option<Press>,
    pub subtitle: Option<AnyElement>,
    pub action: Option<Action>,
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
    let beside = Beside {
        back,
        ..Beside::default()
    };
    header_with(beside, title, close, sizing, window, cx)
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

pub(super) fn header_with(
    beside: Beside,
    title: SharedString,
    close: Press,
    sizing: Sizing,
    window: &Window,
    cx: &App,
) -> Div {
    let theme = cx.theme();
    // Their icons are where the content begins and ends, so the buttons go beyond that.
    let hang = -(Place::Sheet.size(sizing) - Place::Sheet.glyph(sizing)) / 2.;
    let named = (names::SHEET_CLOSE, "Close");
    let muted = theme.colors.foreground_muted;
    let close = icon_button(named, Icon::X, muted, Place::Sheet, sizing, theme)
        .tooltip(Tooltip::new("Close", Side::Bottom))
        .on_click(close);
    let Beside {
        icon,
        back,
        subtitle,
        action,
    } = beside;
    let back = back.map(|back| {
        let named = (names::SHEET_BACK, "Back");
        let button = icon_button(named, Icon::ArrowLeft, muted, Place::Sheet, sizing, theme);
        let button = button.tooltip(Tooltip::new("Back", Side::Bottom));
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
        .children(action.map(|action| action.draw(sizing, cx)))
        .child(close);
    let row = div()
        .min_h(px(64.))
        .px_6()
        .py_4()
        .flex()
        .items_center()
        .gap_2()
        .children(icon.map(|icon| icon.draw(icon::MD, sizing).text_color(muted)))
        .children(back)
        .child(title)
        .child(buttons);
    div()
        .flex_none()
        .border_b_1()
        .border_color(theme.colors.border)
        .child(row)
}
