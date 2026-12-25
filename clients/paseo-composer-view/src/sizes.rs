//! How large the parts of the box are, for a mouse and for a finger.

use gpui::{App, Pixels, Window, px};
use paseo_ui::layout::{COMPACT_CONTENT_WIDTH, Sizing, Viewport};
use paseo_ui::pointer::Pointer;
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
    /// The room after the first of them.
    pub(crate) after_first: Pixels,
    /// How much more room is before the last of them.
    pub(crate) before_last: Pixels,
    /// How far the row reaches beyond the text.
    pub(crate) overhang: Pixels,
    /// The same at its start, where the line of the plus begins below the text.
    pub(crate) overhang_before: Pixels,
}

/// Whether the window is as narrow as a phone.
pub(crate) fn is_compact(window: &Window) -> bool {
    let size = window.viewport_size();
    Viewport::new(size.width.into(), size.height.into()).is_compact()
}

/// Between the box and the ends of the area that it is in.
pub const BESIDE_BOX: Pixels = px(16.);

/// Whether the area of the box is too narrow for more than one button and a short hint. The sizes
/// don't depend on that. `width` is of the box, once it has been drawn.
pub(crate) fn is_narrow(width: Option<Pixels>, window: &Window) -> bool {
    let below = px(COMPACT_CONTENT_WIDTH);
    if window.viewport_size().width < below {
        return true;
    }
    width.map_or_else(
        || is_compact(window),
        |width| width + BESIDE_BOX * 2. < below,
    )
}

impl Sizes {
    pub(crate) fn now(window: &Window, cx: &App) -> Self {
        Self::of(if is_compact(window) || Pointer::of(cx).is_finger() {
            Sizing::Touch
        } else {
            Sizing::Pointer
        })
    }

    fn of(sizing: Sizing) -> Self {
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
                after_first: px(0.),
                before_last: px(0.),
                overhang: px(6.),
                overhang_before: px(6.),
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
                after_first: px(-2.),
                before_last: px(6.),
                overhang: px(8.),
                // The plus begins 3.3 points inside its icon.
                overhang_before: px(11.29),
            },
        }
    }
}
