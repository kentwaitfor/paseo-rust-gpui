//! Keys, and text from an input method.

use std::ops::Range;

use gpui::{
    Bounds, Context, EntityInputHandler, KeyDownEvent, KeyUpEvent, ModifiersChangedEvent, Pixels,
    Point, UTF16Selection, Window, point, px, size,
};
use paseo_browser::pastes;
use paseo_browser_link::{Key, PageAsk};

use crate::page::held;
use crate::pane::BrowserPane;

/// The text that an input method still changes.
pub struct Composing {
    text: String,
    selected: Range<usize>,
}

impl BrowserPane {
    pub(crate) fn key_down(
        &mut self,
        event: &KeyDownEvent,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        cx.stop_propagation();
        let stroke = &event.keystroke;
        // As in browsers, no page can keep the person there.
        if self.whole.is_some() && stroke.key == "escape" {
            self.ask(PageAsk::LeaveFullscreen, cx);
            return;
        }
        // With Ctrl or Command a key does something and writes nothing.
        let writes = !stroke.modifiers.control && !stroke.modifiers.platform;
        let ask = PageAsk::KeyDown {
            key: Key::named(stroke.key.clone()),
            text: stroke.key_char.clone().filter(|_| writes),
            repeated: event.is_held,
            held: held(stroke.modifiers, None),
        };
        if pastes(&stroke.key, held(stroke.modifiers, None)) {
            self.share_clipboard(cx);
        }
        self.ask(ask, cx);
    }

    pub(crate) fn key_up(&mut self, event: &KeyUpEvent, _: &mut Window, cx: &mut Context<Self>) {
        let held = held(event.keystroke.modifiers, None);
        let key = Key::named(event.keystroke.key.clone());
        self.ask(PageAsk::KeyUp { key, held }, cx);
        cx.stop_propagation();
    }

    pub(crate) fn modifiers(
        &mut self,
        event: &ModifiersChangedEvent,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let (before, now) = (
            std::mem::replace(&mut self.held, event.modifiers),
            event.modifiers,
        );
        let keys = [
            ("shift", before.shift, now.shift),
            ("control", before.control, now.control),
            ("alt", before.alt, now.alt),
        ];
        let held = held(now, None);
        for (name, was, is) in keys {
            let key = Key::named(name);
            match (was, is) {
                (false, true) => self.ask(
                    PageAsk::KeyDown {
                        key,
                        text: None,
                        repeated: false,
                        held,
                    },
                    cx,
                ),
                (true, false) => self.ask(PageAsk::KeyUp { key, held }, cx),
                _ => {}
            }
        }
    }
}

fn units(text: &str) -> usize {
    text.encode_utf16().count()
}

/// It knows only the text that it changes itself, because the rest is in the page.
impl EntityInputHandler for BrowserPane {
    fn text_for_range(
        &mut self,
        range: Range<usize>,
        _: &mut Option<Range<usize>>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<String> {
        let units: Vec<u16> = self.composing.as_ref()?.text.encode_utf16().collect();
        String::from_utf16(units.get(range)?).ok()
    }

    fn selected_text_range(
        &mut self,
        _: bool,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<UTF16Selection> {
        let range = self
            .composing
            .as_ref()
            .map_or(0..0, |composing| composing.selected.clone());
        Some(UTF16Selection {
            range,
            reversed: false,
        })
    }

    fn marked_text_range(&self, _: &mut Window, _: &mut Context<Self>) -> Option<Range<usize>> {
        self.composing
            .as_ref()
            .map(|composing| 0..units(&composing.text))
    }

    fn unmark_text(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        if self.composing.take().is_some() {
            self.ask(PageAsk::CancelComposition, cx);
        }
    }

    fn replace_text_in_range(
        &mut self,
        _: Option<Range<usize>>,
        text: &str,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let was_composing = self.composing.take().is_some();
        if !text.is_empty() {
            self.ask(PageAsk::Commit { text: text.into() }, cx);
        } else if was_composing {
            self.ask(PageAsk::CancelComposition, cx);
        }
    }

    fn replace_and_mark_text_in_range(
        &mut self,
        _: Option<Range<usize>>,
        text: &str,
        selected: Option<Range<usize>>,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if text.is_empty() {
            self.composing = None;
            self.ask(PageAsk::CancelComposition, cx);
            return;
        }
        let end = units(text);
        let selected = selected.unwrap_or(end..end);
        let ask = PageAsk::Compose {
            text: text.into(),
            selected: (selected.start as u32, selected.end as u32),
        };
        self.ask(ask, cx);
        self.composing = Some(Composing {
            text: text.into(),
            selected,
        });
    }

    fn bounds_for_range(
        &mut self,
        range: Range<usize>,
        bounds: Bounds<Pixels>,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<Bounds<Pixels>> {
        self.composing.as_ref()?;
        let letters = &self.tabs.read(cx).surface(&self.id)?.letters;
        let letter = letters.get(range.start).or(letters.last())?;
        let origin = bounds.origin + point(px(letter.x), px(letter.y));
        Some(Bounds::new(
            origin,
            size(px(letter.width), px(letter.height)),
        ))
    }

    fn character_index_for_point(
        &mut self,
        _: Point<Pixels>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<usize> {
        None
    }
}
