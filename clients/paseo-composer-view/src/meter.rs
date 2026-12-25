//! A ring that fills as an agent has less room to remember more.

use std::f32::consts::TAU;
use std::rc::Rc;

use gpui::prelude::*;
use gpui::{App, Div, Pixels, Role, Stateful, Svg, Window, div, px, svg};
use paseo_composer::Context;
use paseo_ui::color::Color;
use paseo_ui::font::line_height;
use paseo_ui::hover_card::{Around, HoverCard};
use paseo_ui::layout::Sizing;
use paseo_ui::metrics::{self, Metric};
use paseo_ui::names::Named;
use paseo_ui::pointer::Pointer;
use paseo_ui::theme::{ActiveTheme, radius};

use crate::names;
use crate::sizes::{Sizes, is_compact};

/// The same in every theme.
const NEARLY_FULL: Color = Color::hex(0xf59e0b);
const LINE: f32 = 2.;

const TITLE: &str = "Context window";
/// How wide the details are if the provider tells more.
const WIDE: Pixels = px(300.);
/// How much of a window they leave free then.
const FREE: Pixels = px(24.);

pub(crate) fn draw(
    context: Context,
    session: &Rc<[Metric]>,
    sizes: Sizes,
    window: &Window,
    cx: &App,
) -> HoverCard {
    let is_pressed = is_compact(window) || Pointer::of(cx).is_finger();
    let session = session.clone();
    HoverCard::new(
        names::METER,
        names::METER_DETAILS,
        TITLE,
        move |_, cx| {
            let colors = &cx.theme().colors;
            let pressed = colors.surface2;
            ring(context, sizes, cx).when(is_pressed, |meter| {
                meter.active(move |style| style.bg(pressed))
            })
        },
        move |around, window, cx| details(context, &session, around, window, cx).into_any_element(),
    )
}

fn ring(context: Context, sizes: Sizes, cx: &App) -> Stateful<Div> {
    let colors = &cx.theme().colors;
    let percentage = context.percentage();
    let label = percentage.map_or("Context window: No context data".into(), |percentage| {
        format!("Context window {}% used", percentage.round())
    });
    let size = match sizes.sizing {
        Sizing::Pointer => 16.,
        Sizing::Touch => 18.,
    };
    let color = match percentage.unwrap_or(0.) {
        90.0.. if percentage != Some(90.) => colors.destructive,
        70.0.. => NEARLY_FULL,
        _ => colors.foreground_muted,
    };
    let filled = percentage.map(|percentage| (percentage / 100.).clamp(0., 1.) as f32);
    let ring = div()
        .relative()
        .size(px(size))
        .child(circle(size, 1.).text_color(colors.surface3))
        .children(filled.map(|part| circle(size, part).text_color(color)));
    div()
        .named(names::METER)
        .role(Role::Image)
        .aria_label(label)
        .flex_none()
        .size(sizes.disc)
        .rounded(radius::FULL)
        .flex()
        .items_center()
        .justify_center()
        .child(ring)
}

/// A part of a circle from its top on, with round ends.
fn circle(size: f32, part: f32) -> Svg {
    let middle = size / 2.;
    let radius = (size - LINE) / 2.;
    let around = TAU * radius;
    let rest = around * (1. - part);
    let file = format!(
        r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 {size} {size}"><circle cx="{middle}" cy="{middle}" r="{radius}" fill="none" stroke="#000" stroke-width="{LINE}" stroke-linecap="round" stroke-dasharray="{around}" stroke-dashoffset="{rest}" transform="rotate(-90 {middle} {middle})"/></svg>"##
    );
    let circle = svg().data(file.as_bytes());
    circle.absolute().inset_0().size_full()
}

fn details(context: Context, session: &[Metric], around: Around, window: &Window, cx: &App) -> Div {
    let summary = summary(context, session, around, window, cx);
    let list = (!session.is_empty())
        .then(|| metrics::list(session.iter().cloned(), cx).into_any_element());
    let all = div().flex().flex_col();
    let all = match around {
        Around::Sheet => all.gap_4(),
        Around::Card if list.is_none() => all.px_2().py_1(),
        Around::Card => {
            // The width of the card is with its line.
            let width = WIDE.min(window.viewport_size().width - FREE) - px(2.);
            all.w(width).p_3().gap_3()
        }
    };
    all.child(summary).children(list)
}

fn summary(context: Context, session: &[Metric], around: Around, window: &Window, cx: &App) -> Div {
    let theme = cx.theme();
    let (base, small) = (theme.font_sizes.base, theme.font_sizes.sm);
    let line = |size: Pixels| div().text_size(size).line_height(size * 1.4);
    let detail = |text: String| {
        let detail = line(small).text_color(theme.colors.foreground_muted);
        detail.child(text)
    };
    let title = || {
        let title = div().text_size(base).line_height(line_height(base, window));
        title.child(TITLE)
    };
    let tokens = context
        .tokens()
        .unwrap_or_else(|| "No context data".to_owned());
    // The provider's own number is better.
    let has_cost = session
        .iter()
        .any(|metric| metric.label.to_lowercase() == "cost");
    let cost = context.cost().filter(|_| !has_cost);
    div()
        .min_w(px(200.))
        .flex()
        .flex_col()
        .gap(px(6.))
        .text_color(theme.colors.foreground)
        .when(around == Around::Card, |summary| summary.child(title()))
        .children(
            context
                .percentage()
                .map(|percentage| line(base).child(format!("{}% used", percentage.round()))),
        )
        .child(detail(tokens))
        .children(cost.map(|cost| detail(format!("Session cost {cost}"))))
}
