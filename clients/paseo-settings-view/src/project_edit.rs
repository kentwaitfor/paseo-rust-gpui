//! The sheet that changes the name of a project. Paseo's can also change its icon.

use gpui::prelude::*;
use gpui::{Context, Entity, EventEmitter, Pixels, SharedString, Subscription, Window, div, px};
use paseo_ui::form::{State, field, labeled};
use paseo_ui::layout::Sizing;
use paseo_ui::sheet::{Done, Filling};
use paseo_ui::text_button::{Look, TextButton};
use paseo_ui::text_field::{Kind, TextField, TextFieldEvent};

use crate::names;
use crate::projects::Project;

/// The user wants the project to have this name, or none of its own.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Rename(pub(crate) Option<SharedString>);

pub(crate) struct ProjectEdit {
    before: Option<SharedString>,
    field: Entity<TextField>,
    is_saving: bool,
    problem: Option<SharedString>,
    _heard: Subscription,
}

impl EventEmitter<Done> for ProjectEdit {}
impl EventEmitter<Rename> for ProjectEdit {}

impl ProjectEdit {
    pub(crate) fn new(project: &Project, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let field = cx.new(|cx| {
            let name = names::PROJECT_NAME;
            let field = TextField::new(name, "Project name", Kind::Line, window, cx);
            let mut field = field.clear_placeholder();
            field.set_placeholder(project.name.clone(), cx);
            field.set_text(project.own_name.as_deref().unwrap_or_default(), window, cx);
            field
        });
        let heard = cx.subscribe_in(&field, window, |this, _, event, window, cx| match event {
            TextFieldEvent::Changed => {
                this.problem = None;
                cx.notify();
            }
            TextFieldEvent::Return => window.blur(cx),
            TextFieldEvent::Focused | TextFieldEvent::Blurred => cx.notify(),
            TextFieldEvent::Moved | TextFieldEvent::Pasted(_) => {}
        });
        Self {
            before: project.own_name.clone(),
            field,
            is_saving: false,
            problem: None,
            _heard: heard,
        }
    }

    /// None if it is as before.
    fn wanted(&self, cx: &Context<Self>) -> Option<Rename> {
        let text = self.field.read(cx).text().trim();
        let name = (!text.is_empty()).then(|| text.to_owned().into());
        (name != self.before).then_some(Rename(name))
    }

    fn save(&mut self, cx: &mut Context<Self>) {
        if let Some(wanted) = self.wanted(cx).filter(|_| !self.is_saving) {
            self.is_saving = true;
            cx.emit(wanted);
            cx.notify();
        }
    }

    pub(crate) fn hear_saved(&mut self, result: Result<(), String>, cx: &mut Context<Self>) {
        self.is_saving = false;
        match result {
            Ok(()) => cx.emit(Done),
            Err(why) => self.problem = Some(why.into()),
        }
        cx.notify();
    }
}

impl Filling for ProjectEdit {
    const WIDTH: Pixels = px(440.);

    fn title(&self) -> SharedString {
        "Edit project".into()
    }

    fn body(
        &mut self,
        sizing: Sizing,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let problem = self.problem.clone();
        let problem = problem.map(|why| (names::field_problem(&names::PROJECT_NAME), why));
        let state = match (&problem, self.is_saving) {
            (_, true) => State::Disabled,
            (Some(_), false) => State::Wrong,
            (None, false) => State::Usual,
        };
        let around = names::container(&names::PROJECT_NAME);
        let name = field(around, &self.field, state, sizing, window, cx);
        labeled("Name", name, problem, window, cx)
    }

    fn footer(
        &mut self,
        sizing: Sizing,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        const LEAST: Pixels = px(112.);
        let cancel = TextButton::new(names::CANCEL_PROJECT, "Cancel", Look::Second)
            .disabled(self.is_saving)
            .draw(sizing, window, cx)
            .on_click(Box::new(cx.listener(|_, _, _, cx| cx.emit(Done))));
        let save = TextButton::new(names::SAVE_PROJECT_NAME, "Save changes", Look::Main)
            .disabled(self.wanted(cx).is_none())
            .running(self.is_saving)
            .draw(sizing, window, cx)
            .on_click(Box::new(cx.listener(|this, _, _, cx| this.save(cx))));
        div()
            .flex()
            .justify_end()
            .gap_2()
            .child(cancel.min_w(LEAST))
            .child(save.min_w(LEAST))
    }

    fn may_close(&self) -> bool {
        !self.is_saving
    }
}
