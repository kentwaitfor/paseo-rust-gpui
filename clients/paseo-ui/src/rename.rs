//! A dialog in which a person gives something another name.

use std::time::Duration;

use gpui::prelude::*;
use gpui::{
    Context, Entity, EventEmitter, FocusHandle, SharedString, Subscription, Task, Window, div,
};

use crate::font::lines;
use crate::form::{self, State};
use crate::layout::Sizing;
use crate::names::{Name, Named};
use crate::sheet::{Done, Filling};
use crate::text_button::{Look, TextButton};
use crate::text_field::{Kind, TextField, TextFieldEvent};
use crate::theme::ActiveTheme;

/// The dialog has come by then, and has put the keyboard on its first button.
const FOCUS_AFTER: Duration = Duration::from_millis(50);

/// Gives something this name. The error is for the person to read.
pub type Save = Box<dyn Fn(String, &mut gpui::App) -> Task<Result<(), String>>>;

/// Open it as a sheet with the name that it was made with.
pub struct Rename {
    name: Name,
    title: SharedString,
    before: String,
    field: Entity<TextField>,
    save: Save,
    saving: Option<Task<()>>,
    problem: Option<SharedString>,
    /// Of what is around the field, so that Escape still works after Return.
    focus: FocusHandle,
    _heard: Subscription,
    _focus: Task<()>,
}

impl EventEmitter<Done> for Rename {}

impl Rename {
    /// `now` is the name that it has, and the new one has no more than `most` letters.
    pub fn new(
        name: Name,
        title: impl Into<SharedString>,
        now: String,
        most: usize,
        save: Save,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let own = Name::of(name.as_str(), "input");
        let field = cx.new(|cx| {
            let field = TextField::new(own, "Name", Kind::Line, window, cx);
            let mut field = field.at_most(most).clear_placeholder();
            field.set_text(&now, window, cx);
            field
        });
        let wait = cx.background_executor().timer(FOCUS_AFTER);
        let focus = cx.spawn_in(window, async move |rename, cx| {
            wait.await;
            // The user may have closed it.
            let _ = rename.update_in(cx, |rename, window, cx| {
                rename.field.update(cx, |field, cx| {
                    field.focus(window, cx);
                    field.select(0..field.text().len(), window, cx);
                });
            });
        });
        Self {
            name,
            title: title.into(),
            before: now,
            _heard: cx.subscribe_in(&field, window, Self::hear),
            field,
            save,
            saving: None,
            problem: None,
            focus: cx.focus_handle(),
            _focus: focus,
        }
    }

    fn hear(
        &mut self,
        _: &Entity<TextField>,
        event: &TextFieldEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match event {
            TextFieldEvent::Changed => self.problem = None,
            TextFieldEvent::Return => {
                // As in the original, where this ends the typing whatever comes of it.
                window.focus(&self.focus, cx);
                self.submit(window, cx);
            }
            TextFieldEvent::Focused | TextFieldEvent::Blurred => {}
            TextFieldEvent::Moved | TextFieldEvent::Pasted(_) => return,
        }
        cx.notify();
    }

    fn submit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let text = self.field.read(cx).text().to_owned();
        if self.saving.is_some() || text == self.before {
            return;
        }
        if text.trim().is_empty() {
            self.problem = Some("Name is required".into());
            cx.notify();
            return;
        }
        let saved = (self.save)(text, cx);
        self.set_disabled(true, cx);
        self.saving = Some(cx.spawn_in(window, async move |rename, cx| {
            let result = saved.await;
            let _ = rename.update(cx, |rename, cx| {
                rename.set_disabled(false, cx);
                if let Some(done) = rename.saving.take() {
                    done.detach();
                }
                match result {
                    Ok(()) => cx.emit(Done),
                    Err(why) if why.is_empty() => rename.problem = Some("Unable to save".into()),
                    Err(why) => rename.problem = Some(why.into()),
                }
                cx.notify();
            });
        }));
        cx.notify();
    }

    fn set_disabled(&self, is_disabled: bool, cx: &mut Context<Self>) {
        self.field
            .update(cx, |field, cx| field.set_disabled(is_disabled, cx));
    }

    fn part(&self, part: &str) -> Name {
        Name::of(self.name.as_str(), part)
    }
}

impl Filling for Rename {
    const GOES_WITH_PAGE: bool = true;

    fn has_footer(&self) -> bool {
        false
    }

    fn title(&self) -> SharedString {
        self.title.clone()
    }

    fn body(
        &mut self,
        sizing: Sizing,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let is_saving = self.saving.is_some();
        let text = self.field.read(cx).text();
        let can_save = !is_saving && text != self.before && !text.trim().is_empty();
        let state = match (is_saving, &self.problem) {
            (true, _) => State::Disabled,
            (false, Some(_)) => State::Wrong,
            (false, None) => State::Usual,
        };
        let (cancel, submit) = (self.part("cancel"), self.part("submit"));
        let label = if is_saving { "Saving…" } else { "Rename" };
        let cancel = TextButton::new(cancel, "Cancel", Look::Second)
            .disabled(is_saving)
            .draw(sizing, window, cx);
        let submit = TextButton::new(submit, label, Look::Main)
            .disabled(!can_save)
            .draw(sizing, window, cx);
        let small = cx.theme().font_sizes.sm;
        div()
            .track_focus(&self.focus)
            .flex()
            .flex_col()
            .gap_3()
            .pb_2()
            .child(form::field(
                self.part("field"),
                &self.field,
                state,
                sizing,
                window,
                cx,
            ))
            .children(self.problem.clone().map(|problem| {
                div()
                    .named(self.part("error"))
                    .text_size(small)
                    .line_height(lines(window).1)
                    .text_color(form::WRONG)
                    .child(problem)
            }))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(
                        cancel
                            .on_click(Box::new(cx.listener(|_, _, _, cx| cx.emit(Done))))
                            .flex_1(),
                    )
                    .child(
                        submit
                            .on_click(Box::new(cx.listener(|rename, _, window, cx| {
                                rename.submit(window, cx);
                            })))
                            .flex_1(),
                    ),
            )
    }

    fn may_close(&self) -> bool {
        self.saving.is_none()
    }
}
