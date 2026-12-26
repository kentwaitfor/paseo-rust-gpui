//! The form in a sheet, for a window without room for the drawer.

use gpui::prelude::*;
use gpui::{App, Context, Div, Entity, EventEmitter, Pixels, SharedString, Window, div, px};
use paseo_ui::control::Press;
use paseo_ui::layout::Sizing;
use paseo_ui::sheet::{Done, Filling};
use paseo_ui::text_button::{Look, TextButton};

use crate::form::ProfileForm;
use crate::names;

/// What the user wants. The sheet stays until its owner calls [`ProfileSheet::leave`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SheetWish {
    Close,
    Remove,
    /// It is on its way out, for whatever reason.
    Left,
}

pub struct ProfileSheet {
    form: Entity<ProfileForm>,
    title: &'static str,
    is_leaving: bool,
    /// The form is in the drawer now, and can't be in two places.
    is_empty: bool,
}

impl EventEmitter<Done> for ProfileSheet {}
impl EventEmitter<SheetWish> for ProfileSheet {}

impl ProfileSheet {
    pub fn new(form: Entity<ProfileForm>, cx: &mut Context<Self>) -> Self {
        cx.observe(&form, |_, _, cx| cx.notify()).detach();
        Self {
            title: form.read(cx).about(),
            form,
            is_leaving: false,
            is_empty: false,
        }
    }

    /// Leaves the form to the drawer.
    pub(crate) fn give_up(&mut self, cx: &mut Context<Self>) {
        self.is_empty = true;
        self.leave(cx);
    }

    pub fn leave(&mut self, cx: &mut Context<Self>) {
        if !self.is_leaving {
            self.is_leaving = true;
            cx.emit(Done);
        }
    }
}

impl Filling for ProfileSheet {
    const WIDTH: Pixels = px(500.);
    /// Behind the one with the models.
    const STAYS_BEHIND: bool = true;
    const GOES_WITH_PAGE: bool = true;

    fn title(&self) -> SharedString {
        self.title.into()
    }

    fn body(
        &mut self,
        sizing: Sizing,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let fields = (!self.is_empty).then(|| {
            self.form.update(cx, |form, cx| {
                let folds = form.is_new();
                form.fields(true, folds, sizing, window, cx)
            })
        });
        div().children(fields)
    }

    fn footer(
        &mut self,
        sizing: Sizing,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let form = self.form.read(cx);
        let is_saving = form.is_saving();
        let wish =
            |wish| Box::new(cx.listener(move |_, _, _, cx: &mut Context<Self>| cx.emit(wish)));
        let remove = (!form.is_new()).then(|| {
            TextButton::new(names::SHEET_REMOVE, "Remove", Look::Outlined)
                .disabled(is_saving)
                .draw(sizing, window, cx)
                .on_click(wish(SheetWish::Remove))
        });
        let ends = buttons(&self.form, wish(SheetWish::Close), sizing, window, cx);
        div()
            .flex_1()
            .flex()
            .items_center()
            .justify_between()
            .gap_2()
            .child(div().children(remove))
            .child(ends)
    }

    fn close(&mut self, _: &mut Window, cx: &mut Context<Self>) -> bool {
        if !self.form.read(cx).is_saving() {
            cx.emit(SheetWish::Close);
        }
        false
    }

    fn left(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        self.is_leaving = true;
        cx.emit(SheetWish::Left);
    }
}

/// "Cancel" and "Save".
pub(crate) fn buttons(
    form: &Entity<ProfileForm>,
    cancel: Press,
    sizing: Sizing,
    window: &Window,
    cx: &App,
) -> Div {
    let own = form.read(cx);
    let is_saving = own.is_saving();
    let cancel = TextButton::new(names::CANCEL, "Cancel", Look::Second)
        .disabled(is_saving)
        .draw(sizing, window, cx)
        .on_click(cancel);
    let saved = form.clone();
    let save = TextButton::new(names::SAVE, "Save", Look::Main)
        .disabled(!own.can_save())
        .running(is_saving)
        .draw(sizing, window, cx)
        .on_click(Box::new(move |_, _, cx| {
            saved.update(cx, |form, cx| form.save(cx));
        }));
    div()
        .flex()
        .items_center()
        .gap_2()
        .child(cancel)
        .child(save)
}
