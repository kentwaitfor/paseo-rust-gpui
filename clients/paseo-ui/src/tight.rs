//! Text that is exactly as wide as its letters.

use gpui::prelude::*;
use gpui::{
    App, Bounds, ContentMask, ElementId, GlobalElementId, InspectorElementId, LayoutId, Length,
    Pixels, ShapedLine, SharedString, Style, TextAlign, TextRun, TruncateFrom, Window, px, size,
};
use std::slice;

/// A short text on one line. GPUI makes its own texts up to a point wider, and what is beside them
/// moves.
pub fn tight(text: impl Into<SharedString>) -> Tight {
    Tight {
        text: text.into(),
        shortens: false,
    }
}

pub struct Tight {
    text: SharedString,
    shortens: bool,
}

impl Tight {
    /// It ends with "…" where there is less room.
    pub const fn shortens(mut self) -> Self {
        self.shortens = true;
        self
    }
}

pub struct Shaped {
    line: ShapedLine,
    run: TextRun,
    font_size: Pixels,
    height: Pixels,
}

impl Shaped {
    /// The start of the line that has room in `width`.
    fn shorten(&mut self, width: Pixels, window: &Window) {
        // Places snap to the pixels of the screen, which can take a little of the width.
        if self.line.width <= width + px(0.5) {
            return;
        }
        let system = window.text_system();
        let runs = [self.run.clone()];
        let whole = self.line.text.clone();
        let (text, _) = system
            .line_wrapper(self.run.font.clone(), self.font_size)
            .truncate_line(whole.clone(), width, "…", &runs, TruncateFrom::End);
        let shape = |start: &str| {
            let text = format!("{start}…");
            let run = TextRun {
                len: text.len(),
                ..self.run.clone()
            };
            system.shape_line(text.into(), self.font_size, &[run], None)
        };
        // GPUI adds up the letters one by one, and beside each other they can be narrower.
        let mut end = text.trim_end_matches('…').len();
        let mut line = shape(&whole[..end]);
        while let Some(letter) = whole[end..].chars().next() {
            end += letter.len_utf8();
            let longer = shape(&whole[..end]);
            if longer.width > width {
                break;
            }
            line = longer;
        }
        self.line = line;
    }
}

impl Element for Tight {
    type RequestLayoutState = Shaped;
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
        let line = window.text_system().shape_line(
            self.text.clone(),
            font_size,
            slice::from_ref(&run),
            None,
        );
        let room = Style {
            size: size(line.width.into(), height.into()),
            min_size: size(px(0.).into(), Length::Auto),
            flex_shrink: if self.shortens { 1. } else { 0. },
            ..Style::default()
        };
        let id = window.request_layout(room, [], cx);
        let shaped = Shaped {
            line,
            run,
            font_size,
            height,
        };
        (id, shaped)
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
        shaped: &mut Self::RequestLayoutState,
        (): &mut (),
        window: &mut Window,
        cx: &mut App,
    ) {
        if self.shortens {
            shaped.shorten(bounds.size.width, window);
        }
        // Where there is not even room for "…", nothing of it goes beyond.
        let has_room = !self.shortens || shaped.line.width <= bounds.size.width + px(0.5);
        let mask = (!has_room).then_some(ContentMask { bounds });
        window.with_content_mask(mask, |window| {
            // Without its letters there is only an empty place.
            let _ = shaped.line.paint(
                bounds.origin,
                shaped.height,
                TextAlign::Left,
                None,
                window,
                cx,
            );
        });
    }
}
