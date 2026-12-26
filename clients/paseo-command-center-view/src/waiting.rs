//! What is there while the archive has not answered yet.

use std::time::Duration;

use gpui::prelude::*;
use gpui::{Animation, AnimationExt, Div, Pixels, Role, Stateful, div, px, relative};
use paseo_ui::layout::Sizing;
use paseo_ui::names::Named;
use paseo_ui::theme::{Theme, radius};

use crate::names;
use crate::shape::small_button;

/// How much one sees of a row, and how wide its title and what is below are.
const ROWS: [(f32, f32, f32); 5] = [
    (1., 0.44, 0.34),
    (0.85, 0.56, 0.4),
    (0.7, 0.38, 0.28),
    (0.55, 0.5, 0.36),
    (0.4, 0.42, 0.3),
];
const PULSE: Duration = Duration::from_secs(2);

/// Shapes of rows that breathe together.
pub(crate) fn rows(height: Pixels, sizing: Sizing, theme: &Theme) -> Stateful<Div> {
    let color = theme.colors.surface2;
    let shape = move |rounded| div().flex_none().rounded(rounded).bg(color);
    let row = move |(opacity, title, subtitle): (f32, f32, f32), part: f32| {
        let opacity = opacity * (0.4 + 0.8 * part.min(1. - part));
        div()
            .h(height)
            .px_4()
            .flex()
            .items_center()
            .gap_3()
            .opacity(opacity)
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .gap_3()
                    .child(shape(px(4.)).mt(px(1.)).size_4())
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .flex_col()
                            .child(shape(radius::SM).my(px(3.)).h_3().w(relative(title)))
                            .child(
                                shape(radius::SM)
                                    .my(px(3.))
                                    .h(px(10.))
                                    .w(relative(subtitle)),
                            ),
                    ),
            )
            .child(shape(radius::FULL).w(px(84.)).h(small_button(sizing)))
    };
    let pulse = Animation::new(PULSE).repeat();
    div()
        .named(names::LOADING)
        .role(Role::Status)
        .aria_label("Loading...")
        .child(div().with_animation("pulse", pulse, move |rows, part| {
            rows.children(ROWS.map(|look| row(look, part)))
        }))
}
