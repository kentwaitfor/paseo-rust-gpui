//! The card of an account.

use gpui::prelude::*;
use gpui::{AnyElement, App, Div, FontWeight, Role, SharedString, Toggled, Window, div, px};
use paseo_ui::button::{Place, busy_button};
use paseo_ui::card::line;
use paseo_ui::color::Color;
use paseo_ui::control::{Control, Press, Ring, Tooltip};
use paseo_ui::floating::Side;
use paseo_ui::icon::Icon;
use paseo_ui::layout::Sizing;
use paseo_ui::names::Named;
use paseo_ui::theme::{ActiveTheme, icon, radius};
use paseo_ui::toolbar::toolbar_button_in;
use paseo_usage::card::{Card, Row, Status};
use paseo_usage::{Pin, Report, text};

use crate::drawing::{meter, overhang, sentence, small, source_icon, tone};
use crate::names;

/// Paseo's `red[300]`, in every theme.
const RED: Color = Color::hex(0x00fc_a5a5);

/// How the user's wish for something new goes on.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) enum Refresh {
    #[default]
    Idle,
    Pending,
    Failed,
}

/// What a card needs besides its report.
pub(crate) struct Around<'a> {
    pub(crate) report: &'a Report,
    pub(crate) card: Card,
    pub(crate) refresh: Refresh,
    /// Whether its rows can be pinned.
    pub(crate) has_pins: bool,
    /// Where the mouse takes it.
    pub(crate) grip: AnyElement,
    pub(crate) sizing: Sizing,
}

pub(crate) struct Presses<'a> {
    pub(crate) refresh: Press,
    pub(crate) toggle: &'a dyn Fn(Pin) -> Press,
    pub(crate) is_pinned: &'a dyn Fn(&Pin) -> bool,
}

/// Its content, with the room around it.
pub(crate) fn draw(around: Around<'_>, presses: Presses<'_>, window: &Window, cx: &App) -> Div {
    let theme = cx.theme();
    let colors = &theme.colors;
    let Around {
        report,
        card,
        refresh,
        has_pins,
        grip,
        sizing,
    } = around;
    let shows_freshness = sizing == Sizing::Touch && card.is_fetched;
    let notice = card
        .notice
        .clone()
        .map(|notice| sentence(notice, colors.foreground_muted, theme).named(names::NOTICE));
    let messages = (!card.messages.is_empty())
        .then(|| sentence(card.messages.join("\n"), RED, theme).named(names::TROUBLE));
    let rows = card.rows.iter().map(|row| {
        let can_pin = has_pins && row.can_pin;
        let is_pinned = (presses.is_pinned)(&row.pin);
        let pinning = can_pin.then(|| (is_pinned, (presses.toggle)(row.pin.clone())));
        draw_row(report, row, pinning, window, cx)
    });
    let rows = (!card.rows.is_empty()).then(|| div().flex().flex_col().gap_1().children(rows));
    let details = card.details.iter().map(|detail| {
        let label = small(detail.label.clone(), theme, window);
        let value = small(detail.value.clone(), theme, window);
        div()
            .flex()
            .justify_between()
            .gap_2()
            .child(label.text_color(colors.foreground_muted))
            .child(value.flex_none().text_color(colors.foreground))
    });
    let details =
        (!card.details.is_empty()).then(|| div().flex().flex_col().gap_1().children(details));
    let muted = |text: SharedString| small(text, theme, window).text_color(colors.foreground_muted);
    let account = card.account.clone().unwrap_or_default();
    let foot = (card.account.is_some() || shows_freshness).then(|| {
        let freshness = shows_freshness.then(|| {
            let freshness = muted(card.freshness.clone().into());
            freshness.named(names::FRESHNESS).flex_none()
        });
        div()
            .flex()
            .items_center()
            .gap_2()
            .child(muted(account.into()).flex_1())
            .children(freshness)
    });
    let failure = (refresh == Refresh::Failed)
        .then(|| sentence(text::REFRESH_FAILED, RED, theme).named(names::REFRESH_TROUBLE));
    let button = refresh_button(report, &card, (refresh, presses.refresh), sizing, cx);
    div()
        .flex()
        .flex_col()
        .gap_3()
        .p_4()
        .child(head((report, &card), grip, button, sizing, window, cx))
        .children(notice)
        .children(messages)
        .children(rows)
        .children(details)
        .children(foot)
        .children(failure)
}

/// The grip hangs before its icon, so that it moves nothing when it shows.
fn head(
    (report, card): (&Report, &Card),
    grip: AnyElement,
    button: Control,
    sizing: Sizing,
    window: &Window,
    cx: &App,
) -> Div {
    let theme = cx.theme();
    let colors = &theme.colors;
    let base = theme.font_sizes.base;
    let name = div()
        .min_w_0()
        .truncate()
        .text_size(base)
        .line_height(line(base, window))
        .text_color(colors.foreground)
        .child(report.source_label.clone());
    let plan = card.plan.clone().map(|plan| {
        div()
            .flex_none()
            .px(px(6.))
            .py(px(1.))
            .rounded(radius::FULL)
            .border_1()
            .border_color(colors.border)
            .bg(colors.surface3)
            .child(small(plan, theme, window).text_color(colors.foreground_muted))
    });
    let status = card.status.map(|status| {
        let color = match status {
            Status::Error => colors.signals.status_danger,
            Status::Unavailable => colors.foreground_muted,
        };
        div()
            .flex_none()
            .flex()
            .items_center()
            .gap(px(6.))
            .child(div().size(px(8.)).rounded(radius::FULL).bg(color))
            .child(small(status.label(), theme, window).text_color(colors.foreground_muted))
    });
    div()
        .relative()
        .flex()
        .items_center()
        .gap_2()
        .ml(px(-16.))
        .pl_4()
        .my(px(-8.))
        .py_2()
        .child(grip)
        .child(source_icon(report.icon.as_deref(), icon::SM, sizing, theme))
        .child(name)
        .children(plan)
        .child(div().flex_1())
        .children(status)
        .child(button)
}

fn refresh_button(
    report: &Report,
    card: &Card,
    (refresh, press): (Refresh, Press),
    sizing: Sizing,
    cx: &App,
) -> Control {
    let theme = cx.theme();
    let named = (
        names::refresh(&report.id),
        format!("Refresh {}", report.source_label),
    );
    let button = if refresh == Refresh::Pending {
        busy_button(named, Place::Block, sizing, theme).disabled(true)
    } else {
        toolbar_button_in(Place::Block, named, Icon::RotateCw, sizing, theme).on_click(press)
    };
    let over = -overhang(sizing);
    let freshness = Tooltip::new(card.freshness.clone(), Side::Top).small();
    button.tooltip(freshness).my(over).mr(over)
}

/// `pinning` tells whether the row is pinned and what changes that.
fn draw_row(
    report: &Report,
    row: &Row,
    pinning: Option<(bool, Press)>,
    window: &Window,
    cx: &App,
) -> AnyElement {
    let theme = cx.theme();
    let colors = &theme.colors;
    let name = names::pin(&row.pin);
    let mark = pinning.as_ref().map(|(is_pinned, _)| {
        let (glyph, says) = if *is_pinned {
            let glyph = Icon::Pin.draw_filled(icon::XS);
            (glyph.text_color(colors.foreground), "Unpin")
        } else {
            let glyph = Icon::Pin.draw(icon::XS, Sizing::Pointer);
            (glyph.text_color(colors.foreground_muted), "Pin")
        };
        let mark = names::pin_mark(&name);
        let glyph = div()
            .named(mark.clone())
            .w(px(12.))
            .flex_none()
            .child(glyph);
        Control::new(mark, glyph, Ring::Missing)
            .inert(true)
            .tooltip(Tooltip::new(says, Side::Top).small())
    });
    let label = small(row.label.clone(), theme, window);
    let value = small(row.value.clone(), theme, window);
    let head = div()
        .flex()
        .items_center()
        .gap_2()
        .text_color(colors.foreground)
        .child(label.flex_1().font_weight(FontWeight::MEDIUM))
        .child(value)
        .children(mark);
    // They wrap only between two of them, after the dot.
    let points = (!row.points.is_empty()).then(|| {
        let size = theme.font_sizes.sm;
        div()
            .text_size(size)
            .line_height(line(size, window))
            .text_color(colors.foreground_muted)
            .child(row.points.join("\u{a0}· "))
    });
    let content = div()
        .flex()
        .flex_col()
        .gap(px(3.))
        .py(px(6.))
        .child(head)
        .children(
            row.meter
                .map(|(share, how)| meter(share, tone(how, theme), theme)),
        )
        .children(points)
        .named(name.clone());
    let Some((is_pinned, toggle)) = pinning else {
        return content.into_any_element();
    };
    let content = content
        .role(Role::CheckBox)
        .aria_label(row.pin_label(report))
        .aria_toggled(if is_pinned {
            Toggled::True
        } else {
            Toggled::False
        });
    let content = Control::new(name, content, Ring::Around(px(0.)));
    content.on_click(toggle).into_any_element()
}
