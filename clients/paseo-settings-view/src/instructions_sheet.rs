//! The sheet with what a daemon is told about the names and texts that it writes.

use std::rc::Rc;

use gpui::prelude::*;
use gpui::{
    AnyElement, Context, Entity, EventEmitter, Pixels, SharedString, Subscription, Window, div, px,
};
use paseo_settings::host::Change;
use paseo_ui::card::line;
use paseo_ui::form::{State, area, lines_of};
use paseo_ui::layout::Sizing;
use paseo_ui::names::Named;
use paseo_ui::sheet::{self, Done, Filling};
use paseo_ui::text_button::{Look, TextButton};
use paseo_ui::text_field::{TextField, TextFieldEvent};
use paseo_ui::theme::ActiveTheme;

use crate::names;
use crate::tools::HostStore;

const HINT: &str = "Example: Write in Simplified Chinese. Keep phrasing consistent across titles and \
    commits. Do not use em dashes.";
pub(crate) const ABOUT: &str = "Applied to all generated metadata on this host";

pub(crate) struct InstructionsSheet {
    before: String,
    field: Entity<TextField>,
    is_saving: bool,
    problem: Option<SharedString>,
    store: Rc<dyn HostStore>,
    _heard: Subscription,
}

impl EventEmitter<Done> for InstructionsSheet {}

impl InstructionsSheet {
    pub(crate) fn new(
        before: String,
        store: Rc<dyn HostStore>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let kind = lines_of(4, cx);
        let field = cx.new(|cx| {
            let field = TextField::new(names::INSTRUCTIONS, "Instructions", kind, window, cx);
            let mut field = field.clear_placeholder();
            field.set_placeholder(HINT, cx);
            field.set_text(&before, window, cx);
            field
        });
        let heard = cx.subscribe(&field, |this, _, event, cx| match event {
            TextFieldEvent::Changed => {
                this.problem = None;
                cx.notify();
            }
            TextFieldEvent::Focused | TextFieldEvent::Blurred => cx.notify(),
            TextFieldEvent::Return | TextFieldEvent::Moved | TextFieldEvent::Pasted(_) => {}
        });
        // The sheet takes the keyboard while it opens.
        let focused = field.clone();
        window.defer(cx, move |window, cx| {
            focused.update(cx, |field, cx| field.focus(window, cx));
        });
        Self {
            before,
            field,
            is_saving: false,
            problem: None,
            store,
            _heard: heard,
        }
    }

    fn save(&mut self, cx: &mut Context<Self>) {
        let text = self.field.read(cx).text().trim().to_owned();
        let saved = self.store.change(Change::MetadataInstructions(text), cx);
        self.is_saving = true;
        self.problem = None;
        cx.spawn(async move |sheet, cx| {
            let saved = saved.await;
            let _ = sheet.update(cx, |sheet, cx| {
                sheet.is_saving = false;
                match saved {
                    Ok(()) => cx.emit(Done),
                    Err(why) => sheet.problem = Some(why.into()),
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }
}

impl Filling for InstructionsSheet {
    const WIDTH: Pixels = px(560.);
    fn has_footer(&self) -> bool {
        false
    }

    fn title(&self) -> SharedString {
        "Instructions".into()
    }

    fn subtitle(&self, _: Sizing, window: &Window, cx: &Context<Self>) -> Option<AnyElement> {
        Some(sheet::subtitle(ABOUT, window, cx))
    }

    fn body(
        &mut self,
        sizing: Sizing,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let draft = self.field.read(cx).text().trim();
        let may_save = draft != self.before && !self.is_saving;
        let around = names::container(&names::INSTRUCTIONS);
        let text = area(around, &self.field, State::Usual, sizing, window, cx);
        let theme = cx.theme();
        let size = theme.font_sizes.sm;
        let problem = self.problem.clone().map(|why| {
            div()
                .named(names::INSTRUCTIONS_PROBLEM)
                .mt_1()
                .text_size(size)
                .line_height(line(size, window))
                .text_color(theme.colors.signals.status_danger)
                .child(why)
        });
        let cancel = TextButton::new(names::CANCEL_INSTRUCTIONS, "Cancel", Look::Bare)
            .disabled(self.is_saving)
            .draw(sizing, window, cx)
            .on_click(Box::new(cx.listener(|_, _, _, cx| cx.emit(Done))));
        let save = TextButton::new(names::SAVE_INSTRUCTIONS, "Save", Look::Main)
            .disabled(!may_save)
            .draw(sizing, window, cx)
            .on_click(Box::new(cx.listener(|this, _, _, cx| this.save(cx))));
        let buttons = div().flex().justify_end().gap_2();
        div()
            .flex()
            .flex_col()
            .gap_4()
            .child(text)
            .children(problem)
            .child(buttons.child(cancel).child(save))
    }

    fn may_close(&self) -> bool {
        !self.is_saving
    }
}
