//! Numbers that somebody else counted, such as the tokens of a turn, one below the other.

use std::sync::Arc;

use gpui::prelude::*;
use gpui::{App, Div, FontFeatures, SharedString, div};

use crate::theme::ActiveTheme;

/// What a number means for the user.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Tone {
    #[default]
    Plain,
    Good,
    Warning,
    Danger,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Metric {
    pub label: SharedString,
    pub value: SharedString,
    pub tone: Tone,
}

pub fn list(metrics: impl IntoIterator<Item = Metric>, cx: &App) -> Div {
    let rows = metrics.into_iter().map(|metric| row(metric, cx));
    div().flex().flex_col().gap_1p5().children(rows)
}

fn row(metric: Metric, cx: &App) -> Div {
    let theme = cx.theme();
    let size = theme.font_sizes.sm;
    let color = match metric.tone {
        Tone::Plain => theme.colors.foreground,
        Tone::Good => theme.colors.signals.status_success,
        Tone::Warning => theme.colors.signals.status_warning,
        Tone::Danger => theme.colors.signals.status_danger,
    };
    let label = div()
        .min_w_0()
        .flex_shrink(1.)
        .truncate()
        .text_color(theme.colors.foreground_muted)
        .child(metric.label);
    let mut value = div()
        .flex_1()
        .text_right()
        .whitespace_nowrap()
        .text_color(color)
        .child(metric.value);
    // All digits are equally wide.
    value.text_style().font_features = Some(FontFeatures(Arc::new(vec![("tnum".into(), 1)])));
    div()
        .flex()
        .gap_6()
        .text_size(size)
        .line_height(size * 1.4)
        .child(label)
        .child(value)
}
