//! The list of steps in a wide window.

use gpui::prelude::*;
use gpui::{App, Div, FontWeight, Pixels, Role, Window, div, px};
use paseo_setup::{Open, Step};
use paseo_ui::color::Color;
use paseo_ui::control::{Control, Press, Ring};
use paseo_ui::font::lines;
use paseo_ui::icon::Icon;
use paseo_ui::logo::logo;
use paseo_ui::names::Named;
use paseo_ui::theme::{ActiveTheme, Theme, radius};

use crate::names;

const WIDTH: Pixels = px(200.);
const BADGE: Pixels = px(20.);

/// `go_to` makes a press that opens a step.
pub(crate) fn rail(open: Open, go_to: impl Fn(Step) -> Press, window: &Window, cx: &App) -> Div {
    let theme = cx.theme();
    let size = theme.font_sizes.base;
    let brand = div()
        .p_2()
        .mb_4()
        .flex()
        .items_center()
        .gap_2()
        .child(logo(BADGE, theme))
        .child(
            div()
                .truncate()
                .text_color(theme.colors.foreground)
                .font_weight(FontWeight::MEDIUM)
                .child("Paseo"),
        );
    let steps = Step::ALL
        .into_iter()
        .enumerate()
        .map(|(at, step)| item(step, at, open, theme).on_click(go_to(step)));
    div()
        .w(WIDTH)
        .flex_none()
        .p_3()
        // GPUI does not cut it off at the corners of the dialog.
        .rounded_l(radius::XL - px(1.))
        .border_r_1()
        .border_color(theme.colors.border)
        .bg(theme.colors.surface1)
        .text_size(size)
        .line_height(lines(window).0)
        .child(brand)
        .child(div().flex().flex_col().gap_1().children(steps))
}

fn item(step: Step, at: usize, open: Open, theme: &Theme) -> Control {
    let colors = &theme.colors;
    let highlight = colors.surface2;
    let label = match step {
        Step::Appearance => "Appearance",
        Step::Providers => "Providers",
        Step::Projects => "Projects",
        Step::Orchestration => "Orchestration",
    };
    let (is_shown, is_done) = (at == open.index(), at < open.index());
    let (back, edge, front) = if is_shown || is_done {
        (colors.accent, colors.accent, colors.accent_foreground)
    } else {
        (Color::TRANSPARENT, colors.border, colors.foreground_muted)
    };
    let badge = div()
        .size(BADGE)
        .flex_none()
        .flex()
        .items_center()
        .justify_center()
        .rounded(radius::FULL)
        .border_1()
        .border_color(edge)
        .bg(back)
        .text_color(front)
        .map(|badge| match is_done {
            true => badge.child(Icon::Check.draw_thick(px(12.)).text_color(front)),
            false => badge.child((at + 1).to_string()),
        });
    let row = div()
        .named(names::step(step))
        .role(Role::Tab)
        .aria_label(label)
        .aria_selected(is_shown)
        .p_2()
        .flex()
        .items_center()
        .gap_2()
        .rounded(radius::FULL)
        .map(|row| match is_shown {
            true => row.bg(highlight),
            false => row.hover(move |row| row.bg(highlight)),
        })
        .child(badge)
        .child(
            div()
                .truncate()
                .map(|text| match is_shown {
                    true => text
                        .text_color(colors.foreground)
                        .font_weight(FontWeight::MEDIUM),
                    false => text.text_color(colors.foreground_muted),
                })
                .child(label),
        );
    Control::new(names::step(step), row, Ring::Around(radius::FULL))
}
