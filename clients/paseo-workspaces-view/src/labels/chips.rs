//! The labels in the row of a workspace.

use gpui::prelude::*;
use gpui::{Div, Pixels, Stateful, div, px};
use paseo_ui::names::Named;
use paseo_ui::theme::{Theme, radius};
use paseo_workspaces::Label;

use super::{ground, ink};
use crate::names;
use crate::sizes::Sizes;

const INSET: Pixels = px(6.);

/// They get shorter if there is no room. If they come first in their line, the name of the first
/// one begins where the title above it does.
pub(crate) fn chips(labels: &[Label], is_first: bool, sizes: Sizes, theme: &Theme) -> Div {
    div()
        .flex()
        .items_center()
        .gap_2()
        .min_w_0()
        .when(is_first, |chips| chips.ml(-INSET))
        .children(labels.iter().map(|label| chip(label, sizes, theme)))
}

fn chip(label: &Label, sizes: Sizes, theme: &Theme) -> Stateful<Div> {
    div()
        .named(names::label_chip(&label.name))
        .min_w_0()
        .px(INSET)
        .rounded(radius::FULL)
        .bg(ground(label.color, theme))
        .child(
            div()
                .min_w_0()
                .truncate()
                .text_size(theme.font_sizes.sm)
                .line_height(sizes.line())
                .text_color(ink(label.color, theme))
                .child(label.name.as_str().to_owned()),
        )
}
