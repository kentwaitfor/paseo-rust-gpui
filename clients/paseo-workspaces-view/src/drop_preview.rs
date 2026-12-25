//! Shows where a dragged tab would go.

use gpui::prelude::*;
use gpui::{Stateful, div, px, relative};
use paseo_ui::names::Named;
use paseo_ui::theme::{Theme, radius};
use paseo_workspaces::{DropPlace, Side};

use crate::names;

/// Over what a pane shows, which has to be `relative`. The mouse passes through it.
pub fn drop_preview(place: DropPlace, theme: &Theme) -> Stateful<gpui::Div> {
    let half = relative(0.5);
    let accent = theme.colors.accent;
    let cover = div().named(names::DROP_PREVIEW).absolute();
    let cover = match place {
        DropPlace::Middle => cover.inset_2(),
        DropPlace::Beside(Side::Left) => cover.left_0().top_0().bottom_0().w(half),
        DropPlace::Beside(Side::Right) => cover.right_0().top_0().bottom_0().w(half),
        DropPlace::Beside(Side::Above) => cover.left_0().right_0().top_0().h(half),
        DropPlace::Beside(Side::Below) => cover.left_0().right_0().bottom_0().h(half),
    };
    cover
        .rounded(radius::MD)
        .border(px(2.))
        .border_color(accent)
        .bg(accent.alpha(0.6))
}
