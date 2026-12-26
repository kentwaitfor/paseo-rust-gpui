//! What a form says when a daemon refuses the app.

use gpui::prelude::*;
use gpui::{App, FontWeight, Role, SharedString, Window, div, px};
use paseo_hosts::Refusal;
use paseo_ui::font::lines;
use paseo_ui::icon::Icon;
use paseo_ui::layout::Sizing;
use paseo_ui::names::{Name, Named};
use paseo_ui::theme::{ActiveTheme, icon, radius};

use crate::names;

/// The whole, the description, and the words of the host.
pub(crate) type Parts = [Name; 3];
pub(crate) const DIRECT: Parts = [
    names::REFUSAL,
    names::REFUSAL_DESCRIPTION,
    names::REFUSAL_FROM_HOST,
];
pub(crate) const LINK: Parts = [
    names::LINK_REFUSAL,
    names::LINK_REFUSAL_DESCRIPTION,
    names::LINK_REFUSAL_FROM_HOST,
];

pub(crate) const SSH: Parts = [
    names::SSH_REFUSAL,
    names::SSH_REFUSAL_DESCRIPTION,
    names::SSH_REFUSAL_FROM_HOST,
];

pub(crate) fn draw_refusal(
    refusal: &Refusal,
    [whole, own_words, words_of_host]: Parts,
    sizing: Sizing,
    window: &Window,
    cx: &App,
) -> impl IntoElement {
    let theme = cx.theme();
    let color = theme.colors.destructive;
    let small = theme.font_sizes.sm;
    let line = |name: Name, text: SharedString| {
        div()
            .named(name)
            .text_size(small)
            .line_height((small * 1.4).round())
            .text_color(theme.colors.foreground_muted)
            .line_clamp(3)
            .child(text)
    };
    let description = (refusal.description).map(|description| line(own_words, description.into()));
    let from_host =
        (refusal.from_host.clone()).map(|from_host| line(words_of_host, from_host.into()));
    let title = div()
        .flex()
        .items_center()
        .gap_3()
        .child(Icon::CircleX.draw(icon::SM, sizing).text_color(color))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .text_size(theme.font_sizes.base)
                .line_height(lines(window).0)
                .font_weight(FontWeight::MEDIUM)
                .text_color(color)
                .child(refusal.title.clone()),
        );
    div()
        .named(whole)
        .role(Role::Alert)
        .px_4()
        .py_3()
        .flex()
        .flex_col()
        .gap(px(2.))
        .rounded(radius::XL2)
        .border_1()
        .border_color(color.alpha(0.5))
        .child(title)
        .child(
            div()
                .ml(icon::SM + px(12.))
                .flex()
                .flex_col()
                .gap_1()
                .children(description)
                .children(from_host),
        )
}
