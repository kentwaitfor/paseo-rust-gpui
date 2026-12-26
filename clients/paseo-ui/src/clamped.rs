//! Text that has room for a few lines only.

use std::rc::Rc;
use std::slice;

use gpui::prelude::*;
use gpui::{
    App, AvailableSpace, Bounds, ElementId, GlobalElementId, InspectorElementId, LayoutId, Pixels,
    ShapedLine, SharedString, Style, TextAlign, TextRun, TruncateFrom, Window, point, px, size,
};
use paseo_content::breaks::breaks;

/// A text that ends with "…" where it has more than `most` lines. As in a browser, the last line breaks at a word first,
/// and loses letters only if there is no room for the "…" then. GPUI goes on to the last letter that has room.
pub fn clamped(text: impl Into<SharedString>, most: usize) -> Clamped {
    Clamped {
        text: text.into(),
        most,
    }
}

pub struct Clamped {
    text: SharedString,
    most: usize,
}

/// How the text looks where it is.
#[derive(Clone)]
pub struct Look {
    text: SharedString,
    most: usize,
    run: TextRun,
    font_size: Pixels,
    height: Pixels,
}

impl Look {
    fn shape(&self, text: &str, window: &Window) -> ShapedLine {
        let run = TextRun {
            len: text.len(),
            ..self.run.clone()
        };
        window.text_system().shape_line(
            SharedString::from(text.to_owned()),
            self.font_size,
            slice::from_ref(&run),
            None,
        )
    }

    /// Where the rows of a paragraph start, except for the first one.
    fn starts(&self, paragraph: &str, width: Pixels, window: &Window) -> Vec<usize> {
        let line = self.shape(paragraph, window);
        // Places snap to the pixels of the screen, which can take a little of the width.
        let width = width + px(0.5);
        let mut starts = vec![];
        let mut start = 0;
        let mut fits = None;
        for end in breaks(paragraph).into_iter().chain([paragraph.len()]) {
            let has_room = |start: usize| {
                let seen = paragraph[start..end].trim_end().len();
                line.x_for_index(start + seen) - line.x_for_index(start) <= width
            };
            if !has_room(start)
                && let Some(last) = fits.take()
            {
                starts.push(last);
                start = last;
            }
            // A word that is longer than a row is broken anywhere.
            while !has_room(start) {
                let letters = paragraph[start..end].char_indices().skip(1);
                let letters = letters.map(|(at, _)| start + at);
                let inside = |at: &usize| line.x_for_index(*at) - line.x_for_index(start) <= width;
                let Some(first) = letters.clone().next() else {
                    break;
                };
                start = letters.take_while(inside).last().unwrap_or(first);
                starts.push(start);
            }
            fits = Some(end);
        }
        starts
    }

    fn rows(&self, width: Pixels, window: &Window) -> Vec<ShapedLine> {
        let mut rows = vec![];
        for paragraph in self.text.split('\n') {
            let starts = self.starts(paragraph, width, window);
            let ends = starts.iter().copied().chain([paragraph.len()]);
            let starts = [0].into_iter().chain(starts.iter().copied());
            for (start, end) in starts.zip(ends) {
                if rows.len() == self.most {
                    // There is more than can be shown.
                    if let Some(last) = rows.pop() {
                        rows.push(self.shortened(last, width, window));
                    }
                    return rows;
                }
                rows.push(self.shape(&paragraph[start..end], window));
            }
        }
        rows
    }

    fn shortened(&self, row: ShapedLine, width: Pixels, window: &Window) -> ShapedLine {
        let text = format!("{}…", row.text);
        let longer = self.shape(&text, window);
        if longer.width <= width + px(0.5) {
            return longer;
        }
        let run = TextRun {
            len: text.len(),
            ..self.run.clone()
        };
        let (text, _) = window
            .text_system()
            .line_wrapper(self.run.font.clone(), self.font_size)
            .truncate_line(text.into(), width, "…", &[run], TruncateFrom::End);
        self.shape(&text, window)
    }
}

impl Element for Clamped {
    type RequestLayoutState = Rc<Look>;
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
        _: &mut App,
    ) -> (LayoutId, Rc<Look>) {
        let style = window.text_style();
        let look = Rc::new(Look {
            text: self.text.clone(),
            most: self.most,
            run: style.to_run(self.text.len()),
            font_size: style.font_size.to_pixels(window.rem_size()),
            height: window.line_height(),
        });
        let measured = look.clone();
        let id =
            window.request_measured_layout(Style::default(), move |known, available, window, _| {
                let room = known.width.unwrap_or(match available.width {
                    AvailableSpace::Definite(room) => room,
                    AvailableSpace::MinContent => px(0.),
                    AvailableSpace::MaxContent => Pixels::MAX,
                });
                let rows = measured.rows(room, window);
                let widest = rows.iter().map(|row| row.width).fold(px(0.), Pixels::max);
                size(
                    known.width.unwrap_or(widest.min(room)),
                    measured.height * rows.len() as f32,
                )
            });
        (id, look)
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        _: Bounds<Pixels>,
        _: &mut Rc<Look>,
        _: &mut Window,
        _: &mut App,
    ) {
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        look: &mut Rc<Look>,
        (): &mut (),
        window: &mut Window,
        cx: &mut App,
    ) {
        let rows = look.rows(bounds.size.width, window);
        for (at, row) in rows.into_iter().enumerate() {
            let origin = bounds.origin + point(px(0.), look.height * at as f32);
            // Without its letters there is only an empty place.
            let _ = row.paint(origin, look.height, TextAlign::Left, None, window, cx);
        }
    }
}
