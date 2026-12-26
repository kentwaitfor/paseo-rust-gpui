//! Draws the text of a field, what is selected in it, and the caret.

use gpui::prelude::*;
use gpui::{
    App, AvailableSpace, Bounds, ContentMask, ElementId, ElementInputHandler, Entity, Font,
    GlobalElementId, Hsla, InspectorElementId, LayoutId, MouseButton, MouseMoveEvent, MouseUpEvent,
    Pixels, SharedString, Style, TextAlign, TextRun, UnderlineStyle, Window, fill, point, px,
    relative, size,
};

use super::rows::Rows;
use super::{CARET, Kind, TextField};
use crate::theme::ActiveTheme;

pub(super) struct Surface {
    field: Entity<TextField>,
}

impl Surface {
    pub(super) fn new(field: Entity<TextField>) -> Self {
        Self { field }
    }
}

/// How the text looks. It comes from what is around the field.
#[derive(Clone)]
pub(super) struct Look {
    font: Font,
    color: Hsla,
    size: Pixels,
    row_height: Pixels,
}

impl Look {
    fn of(window: &Window) -> Self {
        let style = window.text_style();
        Self {
            font: style.font(),
            color: style.color,
            size: style.font_size.to_pixels(window.rem_size()),
            row_height: window.line_height(),
        }
    }

    fn run(&self, len: usize) -> TextRun {
        TextRun {
            len,
            font: self.font.clone(),
            color: self.color,
            background_color: None,
            underline: None,
            strikethrough: None,
        }
    }

    fn lay(&self, field: &TextField, width: Pixels, window: &Window) -> Rows {
        let text = field.shown.clone();
        let composing = field.edited.composing();
        let runs = match composing.map(|range| field.range_shown(&range)) {
            // As on every system, a line below says that it is not finished.
            Some(range) => {
                let underline = UnderlineStyle {
                    color: Some(self.color),
                    thickness: px(1.),
                    wavy: false,
                };
                let unfinished = TextRun {
                    underline: Some(underline),
                    ..self.run(range.len())
                };
                let after = text.len() - range.end;
                vec![self.run(range.start), unfinished, self.run(after)]
            }
            None => vec![self.run(text.len())],
        };
        self.shape(text, &runs, wrap(field.kind, width), window)
    }

    fn shape(
        &self,
        text: SharedString,
        runs: &[TextRun],
        width: Option<Pixels>,
        window: &Window,
    ) -> Rows {
        Rows::new(text, runs, self.size, self.row_height, width, window)
    }
}

/// How wide rows are at most.
fn wrap(kind: Kind, width: Pixels) -> Option<Pixels> {
    kind.has_lines().then_some(width)
}

/// Everything in the order in which it is drawn.
pub(super) struct Drawn {
    selected: Vec<Bounds<Pixels>>,
    placeholder: Option<Rows>,
    caret: Option<Bounds<Pixels>>,
}

impl Element for Surface {
    type RequestLayoutState = Look;
    type PrepaintState = Drawn;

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
    ) -> (LayoutId, Look) {
        let look = Look::of(window);
        let mut style = Style::default();
        style.size.width = relative(1.).into();
        let Kind::Lines { least, most } = self.field.read(cx).kind else {
            style.size.height = match self.field.read(cx).kind {
                Kind::Page => relative(1.).into(),
                _ => look.row_height.into(),
            };
            return (window.request_layout(style, [], cx), look);
        };
        let (field, own) = (self.field.clone(), look.clone());
        let id = window.request_measured_layout(style, move |known, available, window, cx| {
            let width = known.width.or(match available.width {
                AvailableSpace::Definite(width) => Some(width),
                AvailableSpace::MinContent | AvailableSpace::MaxContent => None,
            });
            let width = width.unwrap_or(px(0.));
            let rows = own.lay(field.read(cx), width, window);
            size(width, rows.height().clamp(least, most.max(least)))
        });
        (id, look)
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        place: Bounds<Pixels>,
        look: &mut Look,
        window: &mut Window,
        cx: &mut App,
    ) -> Drawn {
        let rows = look.lay(self.field.read(cx), place.size.width, window);
        self.field.update(cx, |field, _| field.lay(rows, place));

        let field = self.field.read(cx);
        let rows = field.rows.as_ref().expect("it was laid out");
        let origin = place.origin - field.scrolled;
        let selected = rows.covered(&field.range_shown(&field.edited.selected()));
        let moved = |part: Bounds<Pixels>| Bounds::new(origin + part.origin, part.size);

        let placeholder = field.shown.is_empty().then(|| {
            let text = field.placeholder.clone();
            let colors = &cx.theme().colors;
            let color = if field.has_pale_placeholder {
                colors.foreground_extra_muted
            } else {
                colors.foreground_muted
            };
            let run = TextRun {
                color: color.into(),
                ..look.run(text.len())
            };
            look.shape(text, &[run], wrap(field.kind, place.size.width), window)
        });

        let is_seen = field.is_caret_lit && !field.is_disabled && selected.is_empty();
        let caret = is_seen.then(|| {
            let texts = window.text_system();
            let font = texts.resolve_font(&look.font);
            // It is as high as the font, in the middle of the row.
            let height = texts.ascent(font, look.size) + texts.descent(font, look.size).abs();
            let mut at = origin + rows.place_of(field.caret());
            // After the last character of a full row it would be outside.
            at.x = at.x.min(place.right() - CARET);
            at.y += (look.row_height - height) / 2.;
            Bounds::new(at, size(CARET, height))
        });
        Drawn {
            selected: selected.into_iter().map(moved).collect(),
            placeholder,
            caret,
        }
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        place: Bounds<Pixels>,
        look: &mut Look,
        drawn: &mut Drawn,
        window: &mut Window,
        cx: &mut App,
    ) {
        let focus = self.field.read(cx).focus.clone();
        let handler = ElementInputHandler::new(place, self.field.clone());
        window.handle_input(&focus, handler, cx);
        self.follow_mouse(window, cx);

        let mask = ContentMask { bounds: place };
        window.with_content_mask(Some(mask), |window| {
            let color = cx.theme().colors.terminal.selection_background;
            // As in browsers, it stays selected without the focus, but does not look so.
            if focus.is_focused(window) {
                for part in drawn.selected.drain(..) {
                    window.paint_quad(fill(part, color));
                }
            }
            if let Some(rows) = &drawn.placeholder {
                paint(rows, place.origin, place, look, window, cx);
            }
            // The rows are lent out, because drawing them needs the app.
            let (rows, scrolled) = self
                .field
                .update(cx, |field, _| (field.rows.take(), field.scrolled));
            if let Some(rows) = rows {
                paint(&rows, place.origin - scrolled, place, look, window, cx);
                self.field.update(cx, |field, _| field.rows = Some(rows));
            }
            if let Some(caret) = drawn.caret {
                window.paint_quad(fill(caret, look.color));
            }
        });
    }
}

impl Surface {
    /// While the mouse selects, it may be anywhere.
    fn follow_mouse(&self, window: &mut Window, cx: &App) {
        if self.field.read(cx).drag.is_none() {
            return;
        }
        let field = self.field.clone();
        window.on_mouse_event(move |event: &MouseMoveEvent, phase, window, cx| {
            if phase.bubble() && event.pressed_button == Some(MouseButton::Left) {
                field.update(cx, |field, cx| field.drag_mouse(event.position, window, cx));
            }
        });
        let field = self.field.clone();
        window.on_mouse_event(move |event: &MouseUpEvent, _, _, cx| {
            if event.button == MouseButton::Left {
                field.update(cx, |field, _| field.drag = None);
            }
        });
    }
}

/// Draws the lines that can be seen.
fn paint(
    rows: &Rows,
    origin: gpui::Point<Pixels>,
    place: Bounds<Pixels>,
    look: &Look,
    window: &mut Window,
    cx: &mut App,
) {
    let mut top = origin.y;
    for line in &rows.lines {
        let height = line.size(look.row_height).height;
        if top + height > place.top() && top < place.bottom() {
            let at = point(origin.x, top);
            // It only fails without the font, and then nothing else is drawn either.
            let _ = line.paint(at, look.row_height, TextAlign::Left, None, window, cx);
        }
        top += height;
    }
}
