//! What the system asks and tells an editor: input methods, the keyboard on a screen, dictation.

use std::ops::Range;

use gpui::{
    Autocapitalize, Bounds, ClipboardItem, Context, EntityInputHandler, Pixels, Point,
    TextInputConfiguration, UTF16Selection, Window, point, px, size,
};
use paseo_content::source::Spot;
use paseo_content::source::buffer::{Kind, Selection, Way};

use super::Source;
use super::editing::plain;
use crate::activity;
use crate::text_field::utf16;

impl Source {
    fn whole(&self) -> &str {
        self.buffer.text().whole()
    }

    fn meant(&self, range: Option<Range<usize>>) -> Option<Range<usize>> {
        range.map(|range| utf16::range_to(self.whole(), &range))
    }

    /// The part of a range that is in its first row, in the window.
    fn bounds_of(&self, range: &Range<usize>) -> Option<Bounds<Pixels>> {
        let (from, y) = self.caret_at(Spot::at(range.start))?;
        let (to, below) = self.caret_at(Spot {
            place: range.end,
            ends_row: true,
        })?;
        let height = px(self.laid.as_ref()?.document.setting().line_height as f32);
        let right = if below > y { self.room.width } else { to };
        let width = (right - from).max(px(1.));
        Some(Bounds::new(
            self.origin + point(from, y),
            size(width, height),
        ))
    }
}

impl EntityInputHandler for Source {
    fn text_for_range(
        &mut self,
        range: Range<usize>,
        adjusted: &mut Option<Range<usize>>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<String> {
        let range = utf16::range_to(self.whole(), &range);
        adjusted.replace(utf16::range_from(self.whole(), &range));
        Some(self.whole()[range].to_owned())
    }

    fn selected_text_range(
        &mut self,
        _: bool,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<UTF16Selection> {
        let selection = self.buffer.selection();
        Some(UTF16Selection {
            range: utf16::range_from(self.whole(), &selection.range()),
            reversed: selection.head < selection.anchor,
        })
    }

    fn marked_text_range(&self, _: &mut Window, _: &mut Context<Self>) -> Option<Range<usize>> {
        let composing = self.buffer.composing()?;
        Some(utf16::range_from(self.whole(), &composing))
    }

    fn unmark_text(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        self.buffer.finish_composing();
        cx.notify();
    }

    fn paste(&mut self, item: ClipboardItem, _: &mut Window, cx: &mut Context<Self>) {
        if let Some(text) = item.text() {
            self.paste_text(&text, cx);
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
        if self.write_vim(text, true, window, cx) {
            return;
        }
        let (range, text, now) = (self.meant(range), plain(text), (self.clock)(cx));
        let kind = if self.buffer.composing().is_some() {
            Kind::Composing
        } else {
            Kind::Typing
        };
        self.buffer.write(range, &text, kind, now);
        self.changed(cx);
        self.indent_anew(cx);
        window.invalidate_character_coordinates();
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
        if self.write_vim(text, false, window, cx) {
            return;
        }
        let (range, text, now) = (self.meant(range), plain(text), (self.clock)(cx));
        let selected = selected.map(|selected| utf16::range_to(&text, &selected));
        self.buffer.compose(range, &text, selected, now);
        self.changed(cx);
        window.invalidate_character_coordinates();
    }

    fn bounds_for_range(
        &mut self,
        range: Range<usize>,
        _: Bounds<Pixels>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<Bounds<Pixels>> {
        self.bounds_of(&utf16::range_to(self.whole(), &range))
    }

    fn selection_bounds_for_range(
        &mut self,
        range: Range<usize>,
        _: Bounds<Pixels>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Vec<Bounds<Pixels>> {
        let range = utf16::range_to(self.whole(), &range);
        self.bounds_of(&range).into_iter().collect()
    }

    fn character_index_for_point(
        &mut self,
        at: Point<Pixels>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<usize> {
        let hit = self.hit(at - self.origin)?;
        Some(utf16::from(self.whole(), hit.spot.place))
    }

    fn set_selected_text_range(
        &mut self,
        range: Range<usize>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let range = utf16::range_to(self.whole(), &range);
        let selection = Selection {
            anchor: range.start,
            head: range.end,
        };
        self.select_by(Way::Keys, selection, cx);
        self.moved(false, cx);
        window.invalidate_character_coordinates();
    }

    fn text_length_utf16(&mut self, _: &mut Window, _: &mut Context<Self>) -> Option<usize> {
        Some(utf16::from(self.whole(), self.whole().len()))
    }

    fn accepts_text_input(&self, _: &mut Window, _: &mut Context<Self>) -> bool {
        self.is_editable
    }

    fn text_input_configuration(
        &mut self,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> TextInputConfiguration {
        TextInputConfiguration {
            autocorrect: false,
            autocapitalize: Autocapitalize::None,
            suggestions: false,
            ..TextInputConfiguration::default()
        }
    }
}
