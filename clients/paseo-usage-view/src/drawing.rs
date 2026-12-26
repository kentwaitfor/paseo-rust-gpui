//! What several parts of the usage look like.

use gpui::prelude::*;
use gpui::{AnyElement, Div, Pixels, SharedString, Window, div, px, relative};
use paseo_ui::card::line;
use paseo_ui::color::Color;
use paseo_ui::given_icon::given_icon;
use paseo_ui::icon::Icon;
use paseo_ui::layout::Sizing;
use paseo_ui::theme::{Theme, radius};
use paseo_usage::Tone;

/// The icon of a source, or a gauge if it has none.
pub(crate) fn source_icon(
    icon: Option<&str>,
    size: Pixels,
    sizing: Sizing,
    theme: &Theme,
) -> AnyElement {
    let color = theme.colors.foreground_muted;
    match icon {
        Some(text) => given_icon(text.to_owned(), size, color).into_any_element(),
        None => {
            let gauge = Icon::Gauge.draw(size, sizing);
            gauge.text_color(color).into_any_element()
        }
    }
}

/// A bar that is filled up to `share`, in percent.
pub(crate) fn meter(share: f64, fill: Color, theme: &Theme) -> Div {
    let share = share.clamp(0., 100.) / 100.;
    #[expect(clippy::cast_possible_truncation, reason = "it is between 0 and 1")]
    let share = share as f32;
    div()
        .h(px(6.))
        .rounded(px(3.))
        .bg(theme.colors.surface3)
        .overflow_hidden()
        .child(
            div()
                .h_full()
                .w(relative(share))
                .rounded(radius::FULL)
                .bg(fill),
        )
}

pub(crate) const fn tone(tone: Tone, theme: &Theme) -> Color {
    let signals = &theme.colors.signals;
    match tone {
        Tone::Default | Tone::Ok => signals.status_success,
        Tone::Warning => signals.status_warning,
        Tone::Danger => signals.status_danger,
    }
}

/// A small text on one line.
pub(crate) fn small(text: impl Into<SharedString>, theme: &Theme, window: &Window) -> Div {
    let size = theme.font_sizes.sm;
    div()
        .min_w_0()
        .truncate()
        .text_size(size)
        .line_height(line(size, window))
        .child(text.into())
}

/// A small text on as many lines as it needs.
pub(crate) fn sentence(text: impl Into<SharedString>, color: Color, theme: &Theme) -> Div {
    let size = theme.font_sizes.sm;
    div()
        .text_size(size)
        .line_height(size * 1.4)
        .text_color(color)
        .child(text.into())
}

/// How far a small button goes beyond its icon.
pub(crate) fn overhang(sizing: Sizing) -> Pixels {
    let place = paseo_ui::button::Place::Block;
    (place.size(sizing) - place.glyph(sizing)) / 2.
}
