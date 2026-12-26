//! The daemons that can make the workspace.

use gpui::prelude::*;
use gpui::{AnyElement, App, Div, Pixels, SharedString, Stateful, Window, div, px};
use paseo_ui::color::Color;
use paseo_ui::icon::Icon;
use paseo_ui::layout::Sizing;
use paseo_ui::names::Named;
use paseo_ui::picker::{Choice, Look};
use paseo_ui::theme::{ActiveTheme, Theme, icon, radius};

use super::names;

const DOT: Pixels = px(8.);
const BEYOND: Pixels = px(2.);
/// Of the first line of a row, and what leads it.
const LINE: Pixels = px(18.);
const SMALL_LINE: Pixels = px(16.);
const WAY: Pixels = px(11.);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Link {
    Online,
    Connecting,
    Offline,
}

impl Link {
    fn color(self, theme: &Theme) -> Color {
        let signals = &theme.colors.signals;
        match self {
            Self::Online => signals.status_success,
            Self::Connecting => signals.status_warning,
            Self::Offline => signals.status_danger,
        }
    }
}

/// How a daemon is reached.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Way {
    pub icon: Icon,
    /// Such as "Direct".
    pub label: SharedString,
    pub address: Option<SharedString>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Daemon {
    pub id: String,
    pub label: SharedString,
    /// What kind of machine it is.
    pub icon: Icon,
    pub link: Link,
    pub way: Option<Way>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Pick {
    Host(String),
    Add,
}

/// The machine, with how the connection to it is in the corner. The field with the name `group` is
/// behind it.
pub(super) fn mark(
    host: &Daemon,
    group: SharedString,
    is_compact: bool,
    theme: &Theme,
) -> Stateful<Div> {
    let colors = &theme.colors;
    let machine = host.icon.draw(icon::SM, Sizing::Pointer);
    let (plain, pressed) = if is_compact {
        (colors.surface1, colors.surface2)
    } else {
        (colors.surface0, colors.surface0)
    };
    let hovered = colors.surface2;
    let dot = div()
        .named(names::HOST_DOT)
        .absolute()
        .right(-BEYOND)
        .bottom(-BEYOND)
        .size(DOT)
        .rounded_full()
        .border_1()
        .border_color(plain)
        .bg(host.link.color(theme))
        .group_hover(group.clone(), move |dot| dot.border_color(hovered))
        .group_active(group, move |dot| dot.border_color(pressed));
    div()
        .named(names::HOST_ICON)
        .relative()
        .size(icon::SM)
        .flex_none()
        .child(machine.text_color(colors.foreground_muted))
        .child(dot)
}

fn row(look: Look, theme: &Theme) -> Div {
    let highlight = theme.colors.surface_selected;
    div()
        .flex()
        .gap_2()
        .mx_1()
        .p_2()
        .rounded(radius::MD)
        .when(look.is_active, |row| row.bg(highlight))
        .hover(move |row| row.bg(highlight))
}

fn lead() -> Div {
    let lead = div().w(icon::MD).h(LINE).flex_none().flex();
    lead.items_center().justify_center()
}

/// One of the list. `hosts` are all of them.
pub(super) fn draw(
    choice: &Choice<Pick>,
    look: Look,
    hosts: &[Daemon],
    _: &Window,
    cx: &App,
) -> AnyElement {
    let theme = cx.theme();
    let Pick::Host(id) = &choice.value else {
        return add(choice, look, !hosts.is_empty(), theme).into_any_element();
    };
    let Some(host) = hosts.iter().find(|host| host.id == *id) else {
        return div().into_any_element();
    };
    let (colors, sizes) = (&theme.colors, &theme.font_sizes);
    let is_offline = host.link == Link::Offline;
    let dot = div().size(DOT).rounded_full().bg(host.link.color(theme));
    let machine = host.icon.draw(icon::SM, Sizing::Pointer).flex_none();
    let color = if is_offline {
        colors.foreground_muted
    } else {
        colors.foreground
    };
    let name = div()
        .flex_1()
        .min_w_0()
        .truncate()
        .text_size(sizes.base)
        .line_height(LINE)
        .text_color(color)
        .child(host.label.clone());
    let line = || div().min_w_0().flex().items_center().gap(px(6.));
    let title = line()
        .child(machine.text_color(colors.foreground_muted))
        .child(name);
    let small = || div().text_size(sizes.sm).line_height(SMALL_LINE);
    let way = host.way.as_ref().map(|way| {
        let glyph = way.icon.draw(WAY, Sizing::Pointer);
        let glyph = glyph.text_color(colors.foreground_extra_muted);
        let address = way.address.clone().map(|address| {
            let address = small().min_w_0().truncate().child(address);
            address.text_color(colors.foreground_extra_muted)
        });
        let label = small().flex_none().text_color(colors.foreground_muted);
        line()
            .child(
                div()
                    .w(icon::SM)
                    .flex_none()
                    .flex()
                    .justify_center()
                    .child(glyph),
            )
            .child(label.child(way.label.clone()))
            .children(address)
    });
    let body = div().flex_1().min_w_0().flex().flex_col().gap(px(2.));
    let offline = small()
        .text_color(colors.foreground_extra_muted)
        .child("Offline");
    let check = Icon::Check.draw(icon::SM, Sizing::Pointer);
    let end = div()
        .h(LINE)
        .flex_none()
        .flex()
        .items_center()
        .gap_2()
        .children(is_offline.then_some(offline))
        .children(
            look.is_chosen
                .then(|| check.text_color(colors.foreground_muted)),
        );
    row(look, theme)
        .items_start()
        .child(lead().child(dot))
        .child(body.child(title).children(way))
        .child(end)
        .into_any_element()
}

fn add(choice: &Choice<Pick>, look: Look, has_line: bool, theme: &Theme) -> Div {
    let colors = &theme.colors;
    let plus = Icon::Plus.draw(icon::MD, Sizing::Pointer);
    let label = div()
        .flex_1()
        .min_w_0()
        .truncate()
        .text_size(theme.font_sizes.base)
        .line_height(LINE)
        .text_color(colors.foreground)
        .child(choice.label.clone());
    let line = has_line.then(|| div().h(px(1.)).my_1().bg(colors.border));
    let row = row(look, theme)
        .items_center()
        .child(lead().child(plus.text_color(colors.foreground_muted)))
        .child(label);
    div().children(line).child(row)
}
