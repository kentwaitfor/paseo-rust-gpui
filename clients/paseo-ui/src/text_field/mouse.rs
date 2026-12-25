//! The mouse on a field, and a finger where GPUI makes the same of it.

use std::ops::Range;

use gpui::{Context, MouseDownEvent, Pixels, Point, ScrollEvent, Window, point, px};

use super::rows::Spot;
use super::{Drag, Grain, TextField, TextFieldEvent};

impl TextField {
    pub(super) fn spot_under(&self, position: Point<Pixels>) -> Spot {
        let rows = self.rows.as_ref();
        rows.map_or(Spot::default(), |rows| {
            rows.spot_at(position - self.place.origin + self.scrolled)
        })
    }

    pub(super) fn press_mouse(
        &mut self,
        event: &MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let was_focused = self.focus.is_focused(window);
        let spot = self.spot_under(event.position);
        let at = self.meant_by(spot.at);
        let grain = match event.click_count {
            0 | 1 => Grain::Letter,
            2 => Grain::Word,
            _ => Grain::Line,
        };
        if grain == Grain::Letter && event.modifiers.shift {
            let from = self.edited.selected();
            let anchor = if self.edited.is_reversed() {
                from.end
            } else {
                from.start
            };
            self.move_to(spot, true, window, cx);
            self.drag = Some(Drag {
                grain,
                from: anchor..anchor,
            });
        } else {
            let from = self.around(grain, at);
            self.edited.select(from.start, from.end);
            self.moved(window, cx);
            self.ends_row = spot.ends_row && from.is_empty();
            self.drag = Some(Drag { grain, from });
        }
        self.focus.focus(window, cx);
        if self.selects_all_on_focus && !was_focused {
            self.edited.select(0, self.edited.text().len());
            self.drag = None;
        }
        if !self.is_disabled {
            window.request_virtual_keyboard();
        }
        window.notify_text_selection_changed(&self.focus);
        cx.emit(TextFieldEvent::Moved);
    }

    fn around(&self, grain: Grain, at: usize) -> Range<usize> {
        match grain {
            Grain::Letter => at..at,
            _ if self.kind.is_hidden() => 0..self.edited.text().len(),
            Grain::Word => self.edited.word_at(at),
            Grain::Line => self.edited.line_at(at),
        }
    }

    pub(super) fn drag_mouse(
        &mut self,
        position: Point<Pixels>,
        window: &Window,
        cx: &mut Context<Self>,
    ) {
        let Some(drag) = &self.drag else {
            return;
        };
        let spot = self.spot_under(position);
        let at = self.meant_by(spot.at);
        let (from, to) = (drag.from.clone(), self.around(drag.grain, at));
        let (anchor, caret) = if at < from.start {
            (from.end, to.start)
        } else {
            (from.start, to.end.max(from.end))
        };
        if (anchor, caret) == self.ends() {
            return;
        }
        self.edited.select(anchor, caret);
        self.moved(window, cx);
        self.ends_row = spot.ends_row;
        window.notify_text_selection_changed(&self.focus);
        cx.emit(TextFieldEvent::Moved);
    }

    /// Where the selection began, and where the caret is.
    fn ends(&self) -> (usize, usize) {
        let Range { start, end } = self.edited.selected();
        if self.edited.is_reversed() {
            (end, start)
        } else {
            (start, end)
        }
    }

    pub(super) fn scroll(&mut self, event: &ScrollEvent, window: &Window, cx: &mut Context<Self>) {
        let Some(rows) = &self.rows else {
            return;
        };
        let delta = event.delta.pixel_delta(rows.row_height);
        let delta = if self.kind.has_lines() {
            point(px(0.), delta.y)
        } else {
            point(delta.x, px(0.))
        };
        let before = self.scrolled;
        self.scrolled = self.within(self.scrolled - delta, rows);
        // At its end, what is around it scrolls.
        if self.scrolled != before {
            cx.stop_propagation();
            window.invalidate_character_coordinates();
            cx.notify();
        }
    }
}
