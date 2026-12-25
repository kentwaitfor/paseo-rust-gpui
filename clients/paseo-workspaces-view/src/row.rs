//! The row of a workspace.

use gpui::prelude::*;
use gpui::{App, Div, Role, SharedString, div, px};
use jiff::Zoned;
use paseo_ui::control::{Control, Press, Ring};
use paseo_ui::icon::Icon;
use paseo_ui::loader::{SpinnerSize, spinner};
use paseo_ui::names::Named;
use paseo_ui::theme::{ActiveTheme, Theme, icon, radius};
use paseo_workspaces::{Row, State, Workspace};

use crate::ago::ago;
use crate::mark::{self, Backdrop};
use crate::meta::{self, service_label, shown_service};
use crate::names;
use crate::sizes::{END, GAP, Item, PADDING, Sizes, TITLE_LINE};

/// What pressing it does.
pub(crate) struct Presses {
    pub(crate) open: Press,
    /// The page of its pull request.
    pub(crate) open_change: Press,
}

pub(crate) fn row(
    row: &Row,
    is_selected: bool,
    presses: Presses,
    sizes: Sizes,
    now: &Zoned,
    cx: &App,
) -> Control {
    let theme = cx.theme();
    let own = &*row.workspace;
    let name = names::row(&own.key);
    let backdrop = Backdrop {
        item: name.as_str().to_owned().into(),
        is_selected,
    };
    let (hovered, selected) = (
        theme.colors.surface_sidebar_hover,
        theme.colors.surface_sidebar_selected,
    );
    let dim = if own.is_archiving { 0.55 } else { 1. };
    let line = div()
        .flex()
        .items_start()
        .gap_2()
        .child(title(own, &backdrop, theme))
        .child(at_end(own, &backdrop, sizes, now, theme));
    let details = meta::meta(own, presses.open_change, sizes, cx);
    let element = div()
        .group(backdrop.item.clone())
        .named(name.clone())
        .role(Role::Button)
        .aria_label(label(row, sizes))
        .aria_selected(is_selected)
        .flex_none()
        .min_h(sizes.height(Item::Row))
        .mb(GAP)
        .py(PADDING)
        .pl(PADDING)
        .pr(END)
        .flex()
        .items_center()
        .rounded(radius::LG)
        .map(|row| match is_selected {
            true => row.bg(selected),
            false => row
                .hover(move |row| row.bg(hovered))
                .active(move |row| row.bg(selected)),
        })
        .on_click(presses.open)
        .child(
            div()
                .w_full()
                .flex()
                .items_start()
                .gap_2()
                .child(
                    div()
                        .flex_none()
                        .opacity(dim)
                        .child(leading(row, &backdrop, sizes, theme)),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .child(line)
                        .children(details.map(|line| line.opacity(dim))),
                ),
        );
    Control::new(name, element, Ring::Around(radius::LG))
}

/// All that a screen reader says of it.
fn label(row: &Row, sizes: Sizes) -> String {
    let own = &*row.workspace;
    let parts = [
        row.project.clone(),
        Some(own.name.clone()),
        own.change.as_ref().map(|change| change.label()),
        shown_service(own, sizes).map(service_label),
        (own.state != State::Done).then(|| own.state.label().to_owned()),
    ];
    let parts: Vec<_> = parts.into_iter().flatten().collect();
    parts.join(", ")
}

fn leading(row: &Row, backdrop: &Backdrop, sizes: Sizes, theme: &Theme) -> gpui::AnyElement {
    let own = &*row.workspace;
    match (&own.project, &row.project) {
        (Some(key), Some(name)) => {
            mark::project((key, name), Some(own.state), backdrop, sizes, theme)
                .named(names::row_project(&own.key))
                .into_any_element()
        }
        _ => mark::status(own, sizes, theme).into_any_element(),
    }
}

fn title(own: &Workspace, backdrop: &Backdrop, theme: &Theme) -> impl IntoElement {
    let title = div()
        .flex_1()
        .min_w_0()
        .truncate()
        .text_size(theme.font_sizes.base)
        .line_height(TITLE_LINE)
        .text_color(theme.colors.foreground)
        .named(names::title(&own.key));
    let title = if own.is_archiving {
        title.opacity(0.45)
    } else {
        title
            .opacity(0.76)
            .group_hover(backdrop.item.clone(), |title| title.opacity(1.))
    };
    title.child(SharedString::from(own.name.clone()))
}

/// Beside the title: what it waits for, and since when it is how it is.
fn at_end(own: &Workspace, backdrop: &Backdrop, sizes: Sizes, now: &Zoned, theme: &Theme) -> Div {
    let colors = &theme.colors;
    let waits = (own.waits_for > 0).then(|| {
        let drawing = mark::waiting_icon(icon::XS);
        meta::count(
            drawing,
            own.waits_for,
            colors.signals.status_dot_running,
            theme,
        )
        .named(names::waiting_count(&own.key))
    });
    let beats = (own.heartbeats > 0).then(|| {
        let drawing = Icon::HeartPulse.draw(icon::XS, sizes.sizing);
        let many = if own.heartbeats == 1 { "" } else { "s" };
        meta::count(drawing, own.heartbeats, colors.foreground_muted, theme)
            .named(names::heartbeats(&own.key))
            .aria_label(format!("{} heartbeat{many}", own.heartbeats))
    });
    div()
        .flex_none()
        .flex()
        .items_start()
        .gap(px(6.))
        .children(waits)
        .children(beats)
        .child(slot(own, backdrop, sizes, now, theme))
}

/// The time. Without a mouse to find it with, the menu of the row has its place.
fn slot(own: &Workspace, backdrop: &Backdrop, sizes: Sizes, now: &Zoned, theme: &Theme) -> Div {
    let colors = &theme.colors;
    let time = own.since.filter(|_| !sizes.shows_all).map(|since| {
        let color = match backdrop.is_selected {
            true => colors.foreground_sidebar_selected,
            false => colors.foreground_extra_muted,
        };
        let (hovered, pressed) = (
            colors.foreground_sidebar_hover,
            colors.foreground_sidebar_selected,
        );
        div()
            .named(names::TIMESTAMP)
            // It ends where the icons at the end of other items end.
            .mr(px(-2.))
            .whitespace_nowrap()
            .text_size(theme.font_sizes.sm)
            .line_height(TITLE_LINE)
            .text_color(color)
            .when(own.is_archiving, |time| time.opacity(0.))
            .when(!backdrop.is_selected, |time| {
                time.group_hover(backdrop.item.clone(), move |time| time.text_color(hovered))
                    .group_active(backdrop.item.clone(), move |time| time.text_color(pressed))
            })
            .child(ago(since, now).0)
    });
    let is_wide = time.is_some() || sizes.shows_all;
    let spinner = own.is_archiving.then(|| {
        div()
            .named(names::ARCHIVING)
            .absolute()
            .top_0()
            .right_0()
            .w(px(18.))
            .h(TITLE_LINE)
            .flex()
            .items_center()
            .justify_center()
            .child(spinner(
                names::ARCHIVING_SPINNER,
                SpinnerSize::Tiny,
                colors.foreground_muted,
            ))
    });
    div()
        .relative()
        .min_h(TITLE_LINE)
        .when(is_wide, |slot| slot.min_w(px(18.)))
        .flex()
        .flex_col()
        .items_end()
        .children(time)
        .children(spinner)
}
