//! The sheet with what all agents of a daemon are told in addition.

use std::rc::Rc;

use gpui::prelude::*;
use gpui::{Context, Entity, EventEmitter, Pixels, SharedString, Subscription, Window, div, px};
use paseo_settings::host::Change;
use paseo_ui::form::{State, area, lines_of};
use paseo_ui::layout::Sizing;
use paseo_ui::sheet::{Done, Filling};
use paseo_ui::text_button::{Look, TextButton};
use paseo_ui::text_field::{TextField, TextFieldEvent};

use crate::names;
use crate::tools::HostStore;

pub(crate) struct PromptSheet {
    before: String,
    /// What would be saved.
    draft: String,
    field: Entity<TextField>,
    is_saving: bool,
    store: Rc<dyn HostStore>,
    _heard: Subscription,
}

impl EventEmitter<Done> for PromptSheet {}

impl PromptSheet {
    pub(crate) fn new(
        before: String,
        store: Rc<dyn HostStore>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let kind = lines_of(4, cx);
        let field = cx.new(|cx| {
            let field = TextField::new(names::PROMPT, "Append system prompt", kind, window, cx);
            let mut field = field.clear_placeholder();
            field.set_placeholder("Always keep replies concise.", cx);
            field.set_text(&before, window, cx);
            field
        });
        let heard = cx.subscribe(&field, |this, field, event, cx| match event {
            TextFieldEvent::Changed => {
                field.read(cx).text().clone_into(&mut this.draft);
                cx.notify();
            }
            TextFieldEvent::Focused | TextFieldEvent::Blurred => cx.notify(),
            TextFieldEvent::Return | TextFieldEvent::Moved | TextFieldEvent::Pasted(_) => {}
        });
        Self {
            draft: before.clone(),
            before,
            field,
            is_saving: false,
            store,
            _heard: heard,
        }
    }

    /// What was typed stays to see, as in Paseo.
    fn reset(&mut self, cx: &mut Context<Self>) {
        self.before.clone_into(&mut self.draft);
        cx.notify();
    }

    fn save(&mut self, cx: &mut Context<Self>) {
        let change = Change::SystemPrompt(self.draft.clone());
        let saved = self.store.change(change, cx);
        self.is_saving = true;
        cx.spawn(async move |sheet, cx| {
            let saved = saved.await;
            let _ = sheet.update(cx, |sheet, cx| {
                sheet.is_saving = false;
                // Paseo says nothing if it failed. The sheet only stays.
                if saved.is_ok() {
                    cx.emit(Done);
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }
}

impl Filling for PromptSheet {
    const WIDTH: Pixels = px(560.);
    fn has_footer(&self) -> bool {
        false
    }

    fn title(&self) -> SharedString {
        "Append system prompt".into()
    }

    fn body(
        &mut self,
        sizing: Sizing,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let is_same = self.draft == self.before;
        let is_disabled = is_same || self.is_saving;
        let around = names::container(&names::PROMPT);
        let text = area(around, &self.field, State::Usual, sizing, window, cx);
        let reset = TextButton::new(names::RESET_PROMPT, "Reset", Look::Bare)
            .disabled(is_disabled)
            .draw(sizing, window, cx)
            .on_click(Box::new(cx.listener(|this, _, _, cx| this.reset(cx))));
        let label = if self.is_saving { "Saving..." } else { "Save" };
        let save = TextButton::new(names::SAVE_PROMPT, label, Look::Main)
            .disabled(is_disabled)
            .draw(sizing, window, cx)
            .on_click(Box::new(cx.listener(|this, _, _, cx| this.save(cx))));
        let buttons = div().flex().justify_end().gap_2();
        div()
            .flex()
            .flex_col()
            .gap_4()
            .child(text)
            .child(buttons.child(reset).child(save))
    }

    fn may_close(&self) -> bool {
        !self.is_saving
    }
}
