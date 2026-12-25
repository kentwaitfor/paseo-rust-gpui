//! Text that is exactly as wide as its letters.

use gpui::prelude::*;
use gpui::{
    App, Bounds, ElementId, GlobalElementId, InspectorElementId, LayoutId, Pixels, ShapedLine,
    SharedString, Style, TextAlign, Window, size,
};

/// A short text on one line. GPUI makes its own texts up to a point wider, and what is beside them
/// moves.
pub fn tight(text: impl Into<SharedString>) -> Tight {
    Tight { text: text.into() }
}

pub struct Tight {
    text: SharedString,
}

impl Element for Tight {
    type RequestLayoutState = (ShapedLine, Pixels);
    type PrepaintState = ();

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static std::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, Self::RequestLayoutState) {
        let style = window.text_style();
        let font_size = style.font_size.to_pixels(window.rem_size());
        let height = window.line_height();
        let run = style.to_run(self.text.len());
        let line = window
            .text_system()
            .shape_line(self.text.clone(), font_size, &[run], None);
        let room = Style {
            size: size(line.width.into(), height.into()),
            flex_shrink: 0.,
            ..Style::default()
        };
        let id = window.request_layout(room, [], cx);
        (id, (line, height))
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        _: Bounds<Pixels>,
        _: &mut Self::RequestLayoutState,
        _: &mut Window,
        _: &mut App,
    ) {
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        (line, height): &mut Self::RequestLayoutState,
        (): &mut (),
        window: &mut Window,
        cx: &mut App,
    ) {
        // Without its letters there is only an empty place.
        let _ = line.paint(bounds.origin, *height, TextAlign::Left, None, window, cx);
    }
}
