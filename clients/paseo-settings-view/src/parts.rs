//! What every page is made of.

use std::time::Duration;

use gpui::prelude::*;
use gpui::{AnyElement, Div, Pixels, Role, SharedString, Window, div, px, relative};
use paseo_ui::control::{Control, Ring, Tooltip};
use paseo_ui::floating::Side;
use paseo_ui::font::line_height;
use paseo_ui::icon::Icon;
use paseo_ui::layout::Sizing;
use paseo_ui::names::Named;
use paseo_ui::theme::{Theme, icon, radius};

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
    section_with(title, Beside::default(), content, theme, window)
}

/// What stands beside the title of a section.
#[derive(Default)]
pub(crate) struct Beside {
    pub(crate) info: Option<&'static str>,
    pub(crate) end: Option<AnyElement>,
}

pub(crate) fn section_with(
    title: &'static str,
    beside: Beside,
    content: impl IntoElement,
    theme: &Theme,
    window: &Window,
) -> Div {
    let info = beside.info.map(|text| {
        let name = names::info(title);
        let button = div()
            .named(name.clone())
            .role(Role::Button)
            .aria_label(format!("About {title}"))
            .p_1()
            .ml(px(-4.))
            .child(
                Icon::Info
                    .draw(icon::SM, Sizing::Pointer)
                    .text_color(theme.colors.foreground_muted),
            );
        let mut tip = Tooltip::new(text, Side::Top);
        tip.delay = Duration::ZERO;
        Control::new(name, button, Ring::Around(radius::MD)).tooltip(tip)
    });
    // A button there makes the line no higher.
    let end = beside
        .end
        .map(|end| div().h_0().flex().items_center().child(end));
    let size = theme.font_sizes.sm;
    div()
        .mb_6()
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .gap_2()
                .mb_3()
                .ml_1()
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap_2()
                        .child(
                            div()
                                .named(names::text(title))
                                .text_size(size)
                                .line_height(line(size, window))
                                .text_color(theme.colors.foreground_muted)
                                .child(SharedString::from(title)),
                        )
                        .children(info),
                )
                .children(end),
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

/// Rows with lines between them.
pub(crate) fn rows(rows: impl IntoIterator<Item = Div>, theme: &Theme) -> Div {
    let line = theme.colors.border;
    let rows = rows.into_iter().enumerate().map(|(at, row)| {
        let row = div().child(row);
        if at == 0 {
            row
        } else {
            row.border_t_1().border_color(line)
        }
    });
    card(theme).children(rows)
}

/// How much room the control of a row takes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Room {
    /// What it needs.
    Own,
    /// A fixed width beside the text, and all there is below it.
    Fill,
}

/// Something that can be chosen. Its control goes below the text if there is no room beside it.
pub(crate) fn row(
    (title, hint): (SharedString, Option<SharedString>),
    (control, room): (AnyElement, Room),
    sizing: Sizing,
    theme: &Theme,
    window: &Window,
) -> Div {
    let (base, small) = (theme.font_sizes.base, theme.font_sizes.sm);
    let title = div()
        .named(names::text(&title))
        .text_size(base)
        .line_height(line(base, window))
        .text_color(theme.colors.foreground)
        .child(title);
    let least = if hint.is_some() { 120. } else { 100. };
    let hint = hint.map(|hint| {
        div()
            .named(names::text(&hint))
            .mt_1()
            .text_size(small)
            .line_height(line(small, window))
            .text_color(theme.colors.foreground_muted)
            .child(hint)
    });
    let mut text = div()
        .flex()
        .items_center()
        .flex_shrink(1.)
        .flex_basis(px(least))
        .min_w_0()
        .child(div().flex_1().min_w_0().child(title).children(hint));
    text.style().flex_grow = Some(999.);
    let control = div()
        .flex_shrink(1.)
        .min_w_0()
        .max_w(relative(1.))
        .map(|around| match room {
            Room::Own => around.flex_grow(0.),
            Room::Fill => around.flex_grow(1.).flex_basis(px(240.)),
        })
        .child(control);
    // As tall as one with a switch.
    let switch = match sizing {
        Sizing::Pointer => px(20.),
        Sizing::Touch => px(26.),
    };
    div()
        .flex()
        .flex_wrap()
        .items_center()
        // What is lower than a switch stays at the top.
        .content_start()
        .justify_between()
        .gap_3()
        .p_4()
        .min_h(switch + px(32.))
        .child(text)
        .child(control)
}
