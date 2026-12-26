//! Text that is exactly as wide as its letters.

use gpui::prelude::*;
use gpui::{
    App, Bounds, ContentMask, ElementId, GlobalElementId, InspectorElementId, LayoutId, Length,
    Pixels, ShapedLine, SharedString, Style, TextAlign, TextRun, TruncateFrom, Window, fill, point,
    px, size,
};
use std::ops::Range;

use crate::color::Color;
use crate::font::reach_of;

/// A short text on one line. GPUI makes its own texts up to a point wider, and what is beside them
/// moves.
pub fn tight(text: impl Into<SharedString>) -> Tight {
    Tight {
        text: text.into(),
        shortens: false,
        parts: vec![],
    }
}

pub struct Tight {
    text: SharedString,
    shortens: bool,
    parts: Vec<Part>,
}

/// A part of a text that looks different.
#[derive(Debug, Clone, PartialEq)]
pub struct Part {
    /// In bytes.
    pub range: Range<usize>,
    pub color: Color,
    /// Behind the letters. It is as high as they can get, and not as the line.
    pub background: Option<Color>,
}

impl Tight {
    /// They follow each other, and do not meet.
    #[must_use]
    pub fn parts(mut self, parts: Vec<Part>) -> Self {
        self.parts = parts;
        self
    }

    fn runs(&self, plain: &TextRun) -> Vec<TextRun> {
        let mut runs = vec![];
        let mut end = 0;
        let run = |len, color| TextRun {
            len,
            color,
            ..plain.clone()
        };
        for part in &self.parts {
            if part.range.start > end {
                runs.push(run(part.range.start - end, plain.color));
            }
            runs.push(run(part.range.len(), part.color.into()));
            end = part.range.end;
        }
        if end < self.text.len() || runs.is_empty() {
            runs.push(run(self.text.len() - end, plain.color));
        }
        runs
    }

    /// It ends with "…" where there is less room.
    pub const fn shortens(mut self) -> Self {
        self.shortens = true;
        self
    }
}

pub struct Shaped {
    line: ShapedLine,
    runs: Vec<TextRun>,
    font_size: Pixels,
    height: Pixels,
    /// How much of the text is there, in bytes.
    len: usize,
}

const MORE: &str = "…";

impl Shaped {
    /// The start of the line that has room in `width`.
    fn shorten(&mut self, width: Pixels, window: &Window) {
        // Places snap to the pixels of the screen, which can take a little of the width.
        if self.line.width <= width + px(0.5) {
            return;
        }
        let Some(first) = self.runs.first() else {
            return;
        };
        let system = window.text_system();
        let whole = self.line.text.clone();
        let (text, _) = system
            .line_wrapper(first.font.clone(), self.font_size)
            .truncate_line(whole.clone(), width, MORE, &self.runs, TruncateFrom::End);
        let shape = |end: usize| {
            let text = format!("{}{MORE}", &whole[..end]);
            system.shape_line(text.into(), self.font_size, &self.runs_to(end), None)
        };
        // GPUI adds up the letters one by one, and beside each other they can be narrower.
        let mut end = text.trim_end_matches(MORE).len();
        let mut line = shape(end);
        while let Some(letter) = whole[end..].chars().next() {
            let longer = shape(end + letter.len_utf8());
            if longer.width > width {
                break;
            }
            end += letter.len_utf8();
            line = longer;
        }
        self.line = line;
        self.len = end;
    }

    /// For the text up to here with [`MORE`] behind it, which looks as what is before it.
    fn runs_to(&self, end: usize) -> Vec<TextRun> {
        let mut runs = vec![];
        let mut start = 0;
        for run in &self.runs {
            if start >= end && !runs.is_empty() {
                break;
            }
            let len = run.len.min(end - start);
            runs.push(TextRun { len, ..run.clone() });
            start += len;
        }
        if let Some(last) = runs.last_mut() {
            last.len += MORE.len();
        }
        runs
    }

    fn paint_backgrounds(&self, parts: &[Part], place: Bounds<Pixels>, window: &mut Window) {
        let Some(first) = self.runs.first() else {
            return;
        };
        let (above, below) = reach_of(&first.font, self.font_size, window);
        let top = place.top() + (self.height - above - below) / 2.;
        for part in parts {
            let Some(background) = part.background else {
                continue;
            };
            let x = |at: usize| place.left() + self.line.x_for_index(at.min(self.len));
            let (left, right) = (x(part.range.start), x(part.range.end));
            if left < right {
                let place =
                    Bounds::from_corners(point(left, top), point(right, top + above + below));
                window.paint_quad(fill(place, background));
            }
        }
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
        let runs = self.runs(&style.to_run(self.text.len()));
        let line = window
            .text_system()
            .shape_line(self.text.clone(), font_size, &runs, None);
        let room = Style {
            size: size(line.width.into(), height.into()),
            min_size: size(px(0.).into(), Length::Auto),
            flex_shrink: if self.shortens { 1. } else { 0. },
            ..Style::default()
        };
        let id = window.request_layout(room, [], cx);
        let shaped = Shaped {
            line,
            runs,
            font_size,
            height,
            len: self.text.len(),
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
        shaped.paint_backgrounds(&self.parts, bounds, window);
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
