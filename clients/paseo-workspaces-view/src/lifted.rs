//! What a row or a project looks like while the user drags it.
//!
//! The original enlarges it. GPUI can't do that with text and icons, so here only the boxes and
//! what is between their parts grow.

use gpui::prelude::*;
use gpui::{DefiniteLength, Div, Pixels, div, px, relative};
use paseo_ui::theme::{Theme, radius};

/// The rest of the list shines through.
pub(crate) const OPACITY: f32 = 0.9;
/// Whatever is dragged grows by this.
const GROWTH: f32 = 0.02;
const TWICE: f32 = (1. + GROWTH) * (1. + GROWTH) - 1.;

/// How far a row reaches beyond each side of its place. As it is what is dragged and also looks
/// so, it grows twice.
pub(crate) fn beyond() -> DefiniteLength {
    relative(TWICE / -2.)
}

/// The same for a project. Its header grows once more in it, with [`beyond_group`] too.
pub(crate) fn beyond_group() -> DefiniteLength {
    relative(GROWTH / -2.)
}

/// The box behind a row or a header, which grows sideways by `beyond`. The item itself has a border
/// then, which is as wide as this one but cannot be seen.
pub(crate) fn behind(beyond: DefiniteLength, theme: &Theme) -> Div {
    div().absolute().inset(px(-1.)).child(
        div()
            .absolute()
            .left(beyond)
            .right(beyond)
            .top(self::beyond())
            .bottom(self::beyond())
            .bg(theme.colors.surface_sidebar_selected)
            .border_1()
            .border_color(theme.colors.border)
            .rounded(radius::LG)
            .shadow(vec![theme.shadows.md.cast()]),
    )
}

/// How a project of some items grows upwards and downwards. GPUI draws at whole pixels, so what
/// that adds up to is taken off the end. Otherwise everything below would move.
#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct Spread {
    pub(crate) above: Pixels,
    pub(crate) between: Pixels,
    /// It can be less than nothing.
    pub(crate) end: Pixels,
}

impl Spread {
    pub(crate) fn of(height: Pixels, items: usize) -> Self {
        let more = height * GROWTH;
        let above = (more / 2.).round();
        let between = (more / items.max(1) as f32).round();
        Self {
            above,
            between,
            end: above * 2. - between * items.saturating_sub(1) as f32,
        }
    }
}
