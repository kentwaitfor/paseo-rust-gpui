//! How large the parts of the box are, for a mouse and for a finger.

use gpui::{Pixels, px};
use paseo_ui::layout::Sizing;
use paseo_ui::theme::icon;

#[derive(Debug, Clone, Copy)]
pub(crate) struct Sizes {
    pub(crate) sizing: Sizing,
    pub(crate) radius: Pixels,
    pub(crate) top: Pixels,
    pub(crate) side: Pixels,
    pub(crate) bottom: Pixels,
    /// The row of buttons below the text.
    pub(crate) row: Pixels,
    pub(crate) gap: Pixels,
    /// The round buttons in it.
    pub(crate) disc: Pixels,
    pub(crate) glyph: Pixels,
    /// How much more room is before the last of them.
    pub(crate) before_last: Pixels,
    /// How far the row reaches beyond the text.
    pub(crate) overhang: Pixels,
}

impl Sizes {
    pub(crate) fn of(sizing: Sizing) -> Self {
        let row = px(sizing.toolbar_control());
        match sizing {
            Sizing::Pointer => Self {
                sizing,
                radius: px(16.),
                top: px(16.),
                side: px(16.),
                bottom: px(12.),
                row,
                gap: px(4.),
                disc: px(28.),
                glyph: icon::MD,
                before_last: px(0.),
                overhang: px(6.),
            },
            Sizing::Touch => Self {
                sizing,
                radius: px(26.),
                top: px(12.),
                side: px(16.),
                bottom: px(4.),
                row,
                gap: px(0.),
                disc: px(36.),
                glyph: icon::TOUCH_MD,
                before_last: px(6.),
                overhang: px(8.),
            },
        }
    }
}
