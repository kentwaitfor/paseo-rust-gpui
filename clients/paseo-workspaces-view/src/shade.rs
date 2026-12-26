//! The ends of a row that scrolls fade where there is more of it.

use gpui::prelude::*;
use gpui::{Div, Pixels, ScrollHandle, div, linear_color_stop, linear_gradient, px};
use paseo_ui::color::Color;

const SHADE: Pixels = px(24.);

/// Of the ends that need one. `color` is behind the row.
pub(crate) fn shades(scroll: &ScrollHandle, color: Color) -> impl Iterator<Item = Div> + use<> {
    let (at, most) = (-scroll.offset().x, scroll.max_offset().x);
    let shade = |angle: f32| {
        let shade = linear_gradient(
            angle,
            linear_color_stop(color, 0.),
            linear_color_stop(color.alpha(0.), 1.),
        );
        div().absolute().top_0().bottom_0().w(SHADE).bg(shade)
    };
    let left = (at > px(1.)).then(|| shade(90.).left_0());
    let right = (at < most - px(1.)).then(|| shade(270.).right_0());
    left.into_iter().chain(right)
}
