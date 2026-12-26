//! What the system asks and tells a field: input methods, the keyboard on a screen, dictation.

use std::ops::Range;

use gpui::{
    Autocapitalize, Bounds, ClipboardEntry, ClipboardItem, Context, EntityInputHandler, Pixels,
    Point, TextInputConfiguration, UTF16Selection, Window,
};

use super::edited::utf16;
use super::{DOT, Kind, TextField, TextFieldEvent};
use crate::activity;

impl EntityInputHandler for TextField {
    fn text_for_range(
        &mut self,
        range: Range<usize>,
        adjusted: &mut Option<Range<usize>>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<String> {
        let text = self.edited.text();
        let range = utf16::range_to(text, &range);
        let given = utf16::range_from(text, &range);
        adjusted.replace(given.clone());
        // On the web, others can read this in the page. Dots keep every place where it is.
        Some(if self.kind.is_hidden() {
            DOT.repeat(given.len())
        } else {
            text[range].to_owned()
        })
    }

    fn selected_text_range(
        &mut self,
        _: bool,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<UTF16Selection> {
        Some(UTF16Selection {
            range: utf16::range_from(self.edited.text(), &self.edited.selected()),
            reversed: self.edited.is_reversed(),
        })
    }

    fn marked_text_range(&self, _: &mut Window, _: &mut Context<Self>) -> Option<Range<usize>> {
        let composing = self.edited.composing()?;
        Some(utf16::range_from(self.edited.text(), &composing))
    }

    fn unmark_text(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        if self.is_composing() {
            self.edited.finish_composing();
            cx.emit(TextFieldEvent::Changed);
            cx.notify();
        }
    }

    fn paste(&mut self, item: ClipboardItem, window: &mut Window, cx: &mut Context<Self>) {
        if self.is_disabled {
            return;
        }
        if let Some(text) = item.text() {
            let text = self.with_room(None, &text);
            self.edited.put(None, &text);
            self.changed(window, cx);
        }
        let entries = item.into_entries();
        let others: Vec<_> = entries
            .filter(|entry| !matches!(entry, ClipboardEntry::String(_)))
            .collect();
        if !others.is_empty() {
            cx.emit(TextFieldEvent::Pasted(others));
        }
    }

    fn replace_text_in_range(
        &mut self,
        range: Option<Range<usize>>,
        text: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        activity::wrote(window, cx);
        if self.is_disabled {
            return;
        }
        // The keyboard on a screen writes a line break where others have a key.
        if !self.kind.has_lines() && matches!(text, "\n" | "\r" | "\r\n") {
            cx.emit(TextFieldEvent::Return);
            return;
        }
        let range = range.map(|range| utf16::range_to(self.edited.text(), &range));
        let text = self.with_room(range.as_ref(), text);
        self.edited.type_text(range, &text);
        self.changed(window, cx);
    }

    fn replace_and_mark_text_in_range(
        &mut self,
        range: Option<Range<usize>>,
        text: &str,
        selected: Option<Range<usize>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        activity::wrote(window, cx);
        if self.is_disabled {
            return;
        }
        let range = range.map(|range| utf16::range_to(self.edited.text(), &range));
        let text = self.with_room(range.as_ref(), text);
        let selected = selected.map(|selected| utf16::range_to(&text, &selected));
        self.edited.compose(range, &text, selected);
        self.changed(window, cx);
    }

    fn bounds_for_range(
        &mut self,
        range: Range<usize>,
        _: Bounds<Pixels>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<Bounds<Pixels>> {
        self.bounds_of(&utf16::range_to(self.edited.text(), &range))
    }

    fn selection_bounds_for_range(
        &mut self,
        range: Range<usize>,
        _: Bounds<Pixels>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Vec<Bounds<Pixels>> {
        let Some(rows) = &self.rows else {
            return Vec::new();
        };
        let range = utf16::range_to(self.edited.text(), &range);
        let origin = self.place.origin - self.scrolled;
        let covered = rows.covered(&self.range_shown(&range)).into_iter();
        let covered = covered.map(|part| Bounds::new(origin + part.origin, part.size));
        covered.collect()
    }

    fn character_index_for_point(
        &mut self,
        point: Point<Pixels>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<usize> {
        let at = self.meant_by(self.spot_under(point).at);
        Some(utf16::from(self.edited.text(), at))
    }

    fn set_selected_text_range(
        &mut self,
        range: Range<usize>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let range = utf16::range_to(self.edited.text(), &range);
        self.edited.select(range.start, range.end);
        self.moved(window, cx);
        cx.emit(TextFieldEvent::Moved);
    }

    fn text_length_utf16(&mut self, _: &mut Window, _: &mut Context<Self>) -> Option<usize> {
        let text = self.edited.text();
        Some(utf16::from(text, text.len()))
    }

    fn accepts_text_input(&self, _: &mut Window, _: &mut Context<Self>) -> bool {
        !self.is_disabled
    }

    fn text_input_configuration(
        &mut self,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> TextInputConfiguration {
        let knows_words = self.help.knows_words && !matches!(self.kind, Kind::Secret { .. });
        TextInputConfiguration {
            autocorrect: knows_words,
            autocapitalize: match knows_words {
                true => Autocapitalize::Sentences,
                false => Autocapitalize::None,
            },
            suggestions: knows_words,
            input_action: self.help.action,
        }
    }
}
