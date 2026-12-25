//! All attachments in one button, where the chips have no room.

use gpui::prelude::*;
use gpui::{App, Div, Pixels, Role, Stateful, Window, div, px};
use paseo_attachments::{Entry, count, kinds};
use paseo_ui::font::line_height;
use paseo_ui::icon::Icon;
use paseo_ui::layout::Sizing;
use paseo_ui::names::Named;
use paseo_ui::theme::{ActiveTheme, icon, radius};

use crate::chip::HEIGHT;
use crate::lead::{self, Face};
use crate::names;

const LEAD: Pixels = px(18.);
/// So many of them show what they are.
const LEADS: usize = 3;
const OVERLAP: Pixels = px(5.);

pub(crate) fn draw(
    message: &str,
    entries: &[Entry],
    faces: &[Face],
    sizing: Sizing,
    window: &Window,
    cx: &App,
) -> Stateful<Div> {
    let theme = cx.theme();
    let (colors, sizes) = (&theme.colors, &theme.font_sizes);
    let (count, kinds) = (count(entries), kinds(entries));
    let pressed = colors.surface2;
    let leads = faces.iter().take(LEADS).enumerate().map(|(at, face)| {
        div()
            .flex_none()
            .size(LEAD)
            .when(at > 0, |tile| tile.ml(-OVERLAP))
            .rounded(radius::BASE)
            .overflow_hidden()
            .bg(colors.surface2)
            .child(lead::draw(face, LEAD, radius::BASE, sizing, cx))
    });
    let text = |size: Pixels| {
        div()
            .text_size(size)
            .line_height(line_height(size, window))
            .whitespace_nowrap()
    };
    div()
        .named(names::summary(message))
        .role(Role::Button)
        .aria_label(format!("{count}, {kinds}"))
        .min_w_0()
        .h(HEIGHT)
        .flex()
        .items_center()
        .gap_2()
        .px(px(6.))
        .rounded(radius::MD)
        .border_1()
        .border_color(colors.border_accent)
        .bg(colors.surface1)
        .cursor_pointer()
        .active(move |style| style.bg(pressed))
        .child(div().flex_none().flex().children(leads))
        .child(
            text(sizes.base)
                .flex_none()
                .text_color(colors.foreground)
                .child(count),
        )
        .child(
            text(sizes.sm)
                .min_w_0()
                .truncate()
                .text_color(colors.foreground_muted)
                .child(kinds),
        )
        .child(
            Icon::ChevronUp
                .draw(icon::SM, sizing)
                .text_color(colors.foreground_muted),
        )
}
