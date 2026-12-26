//! The sheet that adds a model to a provider by its ID.

use std::rc::Rc;

use gpui::prelude::*;
use gpui::{Context, Entity, EventEmitter, Pixels, SharedString, Subscription, Window, div, px};
use paseo_settings::host::Change;
use paseo_settings::providers::ProviderChange;
use paseo_ui::form::{State, field, labeled};
use paseo_ui::layout::Sizing;
use paseo_ui::sheet::{Done, Filling};
use paseo_ui::text_button::{Look, TextButton};
use paseo_ui::text_field::{Kind, TextField, TextFieldEvent};

use crate::names;
use crate::tools::HostStore;

pub(crate) struct AddModel {
    provider: String,
    /// The IDs of those that a person added before.
    known: Vec<String>,
    field: Entity<TextField>,
    is_saving: bool,
    problem: Option<SharedString>,
    store: Rc<dyn HostStore>,
    _heard: Subscription,
}

impl EventEmitter<Done> for AddModel {}

impl AddModel {
    pub(crate) fn new(
        provider: String,
        known: Vec<String>,
        store: Rc<dyn HostStore>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let field = cx.new(|cx| {
            let field = TextField::new(names::MODEL_ID, "Model ID", Kind::Line, window, cx);
            let mut field = field.clear_placeholder();
            field.set_placeholder("e.g. openai/gpt-5", cx);
            field
        });
        let heard = cx.subscribe(&field, |this, _, event, cx| match event {
            TextFieldEvent::Return => this.add(cx),
            TextFieldEvent::Changed | TextFieldEvent::Focused | TextFieldEvent::Blurred => {
                cx.notify();
            }
            TextFieldEvent::Moved | TextFieldEvent::Pasted(_) => {}
        });
        Self {
            provider,
            known,
            field,
            is_saving: false,
            problem: None,
            store,
            _heard: heard,
        }
    }

    /// What can be added now.
    fn wanted(&self, cx: &Context<Self>) -> Option<String> {
        let id = self.field.read(cx).text().trim();
        let is_new = !id.is_empty() && !self.known.iter().any(|known| known == id);
        is_new.then(|| id.to_owned())
    }

    fn add(&mut self, cx: &mut Context<Self>) {
        let Some(id) = self.wanted(cx).filter(|_| !self.is_saving) else {
            return;
        };
        let change = Change::Provider(self.provider.clone(), ProviderChange::AddModel(id));
        let saved = self.store.change(change, cx);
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

impl Filling for AddModel {
    const COVERS: [f32; 2] = [0.4, 0.4];
    const WIDTH: Pixels = px(420.);

    fn has_footer(&self) -> bool {
        false
    }

    fn title(&self) -> SharedString {
        "Add custom model".into()
    }

    fn body(
        &mut self,
        sizing: Sizing,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let state = if self.problem.is_some() {
            State::Wrong
        } else {
            State::Usual
        };
        let around = names::container(&names::MODEL_ID);
        let text = field(around, &self.field, state, sizing, window, cx);
        let problem = self.problem.clone();
        let problem = problem.map(|problem| (names::MODEL_PROBLEM, problem));
        let text = labeled("Model ID", text, problem, window, cx);
        let cancel = TextButton::new(names::CANCEL_MODEL, "Cancel", Look::Second)
            .disabled(self.is_saving)
            .draw(sizing, window, cx)
            .on_click(Box::new(cx.listener(|_, _, _, cx| cx.emit(Done))));
        let label = if self.is_saving { "Adding..." } else { "Add" };
        let add = TextButton::new(names::SAVE_MODEL, label, Look::Main)
            .disabled(self.wanted(cx).is_none())
            .running(self.is_saving)
            .draw(sizing, window, cx)
            .on_click(Box::new(cx.listener(|this, _, _, cx| this.add(cx))));
        let buttons = div().flex().justify_end().gap_2();
        div()
            .flex()
            .flex_col()
            .gap_3()
            .child(text)
            .child(buttons.child(cancel).child(add))
    }
}
