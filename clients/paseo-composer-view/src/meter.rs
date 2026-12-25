//! A ring that fills as an agent has less room to remember more.

use std::f32::consts::TAU;

use gpui::prelude::*;
use gpui::{App, Div, Pixels, Role, Stateful, Svg, Window, div, px, svg};
use paseo_composer::Context;
use paseo_ui::color::Color;
use paseo_ui::control::{Control, Details, MOST, Ring};
use paseo_ui::floating::Side;
use paseo_ui::font::line_height;
use paseo_ui::layout::Sizing;
use paseo_ui::names::Named;
use paseo_ui::theme::{ActiveTheme, radius};

use crate::names;
use crate::sizes::Sizes;

/// The same in every theme.
const NEARLY_FULL: Color = Color::hex(0xf59e0b);
const LINE: f32 = 2.;

pub(crate) fn draw(context: Context, sizes: Sizes, window: &Window, cx: &App) -> Control {
    let colors = &cx.theme().colors;
    let percentage = context.percentage();
    let rounded = percentage.map(f64::round);
    let label = rounded.map_or("Context window: No context data".into(), |percentage| {
        format!("Context window {percentage}% used")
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
    let meter = div()
        .named(names::METER)
        .role(Role::Image)
        .aria_label(label)
        .flex_none()
        .size(sizes.disc)
        .rounded(radius::FULL)
        .flex()
        .items_center()
        .justify_center()
        .child(ring);
    Control::new(names::METER, meter, Ring::Around(radius::FULL)).details(Details {
        side: Side::Top,
        delay: std::time::Duration::ZERO,
        most: MOST,
        content: details(context, rounded, window, cx).into_any_element(),
    })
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

fn details(context: Context, percentage: Option<f64>, window: &Window, cx: &App) -> Stateful<Div> {
    let theme = cx.theme();
    let (base, small) = (theme.font_sizes.base, theme.font_sizes.sm);
    let line = |size: Pixels| div().text_size(size).line_height(size * 1.4);
    let text = |text: String| line(base).child(text);
    let detail = |text: String| {
        let detail = line(small).text_color(theme.colors.foreground_muted);
        detail.child(text)
    };
    let tokens = context
        .tokens()
        .unwrap_or_else(|| "No context data".to_owned());
    let title = div().text_size(base).line_height(line_height(base, window));
    div()
        .named(names::METER_DETAILS)
        .min_w(px(200.))
        .flex()
        .flex_col()
        .gap(px(6.))
        .text_color(theme.colors.foreground)
        .child(title.child("Context window"))
        .children(percentage.map(|percentage| text(format!("{percentage}% used"))))
        .child(detail(tokens))
        .children(
            context
                .cost()
                .map(|cost| detail(format!("Session cost {cost}"))),
        )
}
