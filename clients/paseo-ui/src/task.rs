//! One of the things that an agent has set itself to do, on a line of its own.

use gpui::prelude::*;
use gpui::{App, Div, Window, div};

use crate::font::lines;
use crate::icon::Icon;
use crate::layout::Sizing;
use crate::theme::{ActiveTheme, icon};
use crate::tight::tight;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Stage {
    Waiting,
    Running,
    Done,
}

/// It ends with "…" where there is less room than it needs.
pub fn task(text: &str, stage: Stage, window: &Window, cx: &App) -> Div {
    let theme = cx.theme();
    let colors = &theme.colors;
    // What waits has a pale sign, because a stronger one would look like a box to tick.
    let (sign, sign_color, color) = match stage {
        Stage::Waiting => (
            Icon::Circle,
            colors.foreground_extra_muted,
            colors.foreground_muted,
        ),
        Stage::Running => (
            Icon::CircleDot,
            colors.signals.status_dot_running,
            colors.foreground,
        ),
        Stage::Done => (
            Icon::CircleCheck,
            colors.foreground_extra_muted,
            colors.foreground_extra_muted,
        ),
    };
    let one_line = text.split_whitespace().collect::<Vec<_>>().join(" ");
    let text = div()
        .flex()
        .flex_auto()
        .min_w_0()
        .when(stage == Stage::Done, Styled::line_through)
        .child(tight(one_line).shortens());
    div()
        .flex()
        .items_center()
        .gap_2()
        .min_w_0()
        .text_size(theme.font_sizes.base)
        .line_height(lines(window).0)
        .text_color(color)
        // As in the original, a long text makes the sign smaller, but not on a phone.
        .child(
            sign.draw(icon::MD, Sizing::Pointer)
                .text_color(sign_color)
                .flex_shrink(if cfg!(target_os = "ios") { 0. } else { 1. }),
        )
        .child(text)
}
