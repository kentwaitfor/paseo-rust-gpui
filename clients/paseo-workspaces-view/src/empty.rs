//! What stands in the list while it has no rows.

use std::time::Duration;

use gpui::prelude::*;
use gpui::{Animation, AnimationExt, App, Pixels, Role, SharedString, div, px, relative};
use paseo_ui::control::{Control, Press, Ring};
use paseo_ui::icon::Icon;
use paseo_ui::names::{Name, Named};
use paseo_ui::theme::{ActiveTheme, radius};

use crate::names;
use crate::sizes::{END, Item, PADDING, Sizes};

/// Something to do, that looks like the row of a workspace.
pub(crate) struct Offer {
    pub(crate) name: Name,
    pub(crate) icon: Icon,
    pub(crate) title: &'static str,
    pub(crate) about: &'static str,
}

pub(crate) const ADD_PROJECT: Offer = Offer {
    name: names::ADD_PROJECT,
    icon: Icon::FolderPlus,
    title: "Add project",
    about: "Open a folder or repo",
};
pub(crate) const IMPORT_SESSION: Offer = Offer {
    name: names::IMPORT_SESSION,
    icon: Icon::Import,
    title: "Import session",
    about: "Continue a past agent session",
};
pub(crate) const CLEAR_FILTERS: Offer = Offer {
    name: names::CLEAR_FILTERS,
    icon: Icon::FunnelX,
    title: "Clear filters",
    about: "No workspaces match",
};

pub(crate) fn offer(offer: Offer, press: Press, sizes: Sizes, cx: &App) -> Control {
    let theme = cx.theme();
    let group = SharedString::from(offer.name.as_str().to_owned());
    let foreground = theme.colors.foreground;
    let (hovered, pressed) = (
        theme.colors.surface_sidebar_hover,
        theme.colors.surface_sidebar_selected,
    );
    let element = div()
        .group(group.clone())
        .named(offer.name.clone())
        .role(Role::Button)
        .aria_label(offer.title)
        .flex_none()
        .min_h(sizes.height(Item::Row))
        .mb(sizes.gap())
        .py(sizes.padding())
        .pl(PADDING)
        .pr(END)
        .flex()
        .items_start()
        .gap_2()
        .rounded(radius::LG)
        .hover(move |row| row.bg(hovered))
        .active(move |row| row.bg(pressed))
        .on_click(press)
        .child(
            div()
                .w(sizes.icon())
                .h(sizes.title_line())
                .flex_none()
                .flex()
                .items_center()
                .justify_center()
                .child(
                    offer
                        .icon
                        .draw(sizes.icon(), sizes.sizing)
                        .text_color(theme.colors.foreground_muted)
                        .group_hover(group.clone(), move |icon| icon.text_color(foreground)),
                ),
        )
        .child(
            div()
                .flex_1()
                .min_w_0()
                .child(
                    div()
                        .text_size(theme.font_sizes.base)
                        .line_height(sizes.title_line())
                        .text_color(foreground)
                        .opacity(0.76)
                        .group_hover(group, |title| title.opacity(1.))
                        .child(offer.title),
                )
                .child(
                    div()
                        .truncate()
                        .text_size(theme.font_sizes.sm)
                        .line_height(sizes.line())
                        .text_color(theme.colors.foreground_muted)
                        .child(offer.about),
                ),
        );
    Control::new(offer.name, element, Ring::Around(radius::LG))
}

/// Shapes in the places of what will come.
pub(crate) fn loading(cx: &App) -> impl IntoElement {
    let color = cx.theme().colors.surface_sidebar_selected;
    let shape = move |width: Pixels, height: Pixels, radius: Pixels| {
        div()
            .w(width)
            .h(height)
            .flex_none()
            .rounded(radius)
            .bg(color)
    };
    let line = || div().flex().items_center().gap_2().py_2().px_3();
    let header = move || {
        line()
            .my_2()
            .child(shape(px(14.), px(14.), radius::SM))
            .child(shape(px(16.), px(16.), px(4.)))
            .child(shape(px(0.), px(12.), radius::SM).w(relative(0.45)))
    };
    let row = move || {
        line()
            .ml_1()
            .child(shape(px(8.), px(8.), radius::FULL))
            .child(shape(px(0.), px(12.), radius::SM).w_auto().flex_1())
            .child(shape(px(40.), px(20.), radius::MD))
    };
    let sections = [1., 0.7, 0.4].map(|opacity| {
        let rows = div().flex().flex_col().gap_1();
        let rows = rows.children((0..3).map(|_| row()));
        // Without a column, the margins of neighbors would become one.
        let section = div().flex().flex_col().mb_2().opacity(opacity);
        section.child(header()).child(rows)
    });
    div()
        .named(names::LOADING)
        .flex()
        .flex_col()
        .flex_none()
        .pt_2()
        .pb_4()
        .children(sections)
        .with_animation(
            "pulse",
            Animation::new(Duration::from_secs(2)).repeat(),
            |shapes, part| {
                // There and back.
                let part = 1. - (part * 2. - 1.).abs();
                shapes.opacity(0.4 + 0.4 * part)
            },
        )
}
