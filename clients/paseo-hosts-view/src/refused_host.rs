//! What to do about a known host whose daemon refuses the app, such as giving another password.

use gpui::prelude::*;
use gpui::{
    AnyElement, App, Context, Div, Entity, EventEmitter, SharedString, Stateful, Subscription,
    Window, div,
};
use paseo_hosts::{Password, Refusal};
use paseo_ui::alert::{Alert, Kind, Size};
use paseo_ui::form;
use paseo_ui::layout::Sizing;
use paseo_ui::names::{Name, Named};
use paseo_ui::sheet::{self, Done, Filling};
use paseo_ui::text_button::{Look, TextButton};
use paseo_ui::text_field::{TextField, TextFieldEvent};
use paseo_ui::theme::{ActiveTheme, radius};

use crate::fields::{Drawn, Secret, draw_secret, secret};
use crate::names;

/// What the user does about it. The sheet waits until it is told how that went.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Reply {
    Password(Password),
    Retry,
    /// Not now. The sheet goes away.
    Dismiss,
}

pub struct RefusedHost {
    /// What the user calls it.
    host: SharedString,
    refusal: Refusal,
    password: Secret,
    is_trying: bool,
    error: Option<SharedString>,
    lost_keyboard: bool,
    _heard: Subscription,
}

impl EventEmitter<Reply> for RefusedHost {}
impl EventEmitter<Done> for RefusedHost {}

impl RefusedHost {
    pub fn new(
        host: impl Into<SharedString>,
        refusal: Refusal,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let texts = (names::HOST_PASSWORD, "Password", "Enter host password");
        let password = secret(texts, "", window, cx);
        let heard = cx.subscribe_in(&password.field, window, |own, _, event, _, cx| {
            match event {
                TextFieldEvent::Changed => own.error = None,
                TextFieldEvent::Return => own.submit(cx),
                _ => {}
            }
            cx.notify();
        });
        Self {
            host: host.into(),
            refusal,
            password,
            is_trying: false,
            error: None,
            lost_keyboard: false,
            _heard: heard,
        }
    }

    /// The daemon refuses the app for this reason now.
    pub fn follow(
        &mut self,
        host: impl Into<SharedString>,
        refusal: Refusal,
        cx: &mut Context<Self>,
    ) {
        self.host = host.into();
        self.refusal = refusal;
        cx.notify();
    }

    /// The daemon answered, and still refuses the app.
    pub fn refuse(&mut self, is_wrong: bool, window: &mut Window, cx: &mut Context<Self>) {
        self.set_trying(false, cx);
        if is_wrong {
            let field = self.password.field.clone();
            field.update(cx, |field, cx| field.set_text("", window, cx));
            self.error = Some("Incorrect password".into());
            // As in Paseo, which draws another field then.
            self.lost_keyboard = true;
        }
    }

    /// The daemon did not answer.
    pub fn fail(&mut self, why: impl Into<SharedString>, cx: &mut Context<Self>) {
        self.set_trying(false, cx);
        self.error = Some(why.into());
    }

    /// Nothing is left to do.
    pub fn finish(&mut self, cx: &mut Context<Self>) {
        self.is_trying = false;
        cx.emit(Done);
    }

    fn set_trying(&mut self, is_trying: bool, cx: &mut Context<Self>) {
        self.is_trying = is_trying;
        let field = &self.password.field;
        field.update(cx, |field, cx| field.set_disabled(is_trying, cx));
        cx.notify();
    }

    fn submit(&mut self, cx: &mut Context<Self>) {
        if self.is_trying {
            return;
        }
        let reply = if self.refusal.wants_password {
            let text = self.password.field.read(cx).text().to_owned();
            let Some(password) = Password::new(text) else {
                self.error = Some("Enter a password to continue.".into());
                cx.notify();
                return;
            };
            Reply::Password(password)
        } else {
            Reply::Retry
        };
        self.error = None;
        self.set_trying(true, cx);
        cx.emit(reply);
    }

    fn draw_field(&self, sizing: Sizing, window: &Window, cx: &Context<Self>) -> impl IntoElement {
        let drawn = Drawn {
            sizing,
            is_small: true,
            is_disabled: self.is_trying,
            is_wrong: self.error.is_some(),
        };
        let on_eye = Box::new(cx.listener(|own, _, _, cx| {
            own.password.turn(cx);
            cx.notify();
        }));
        let names = (names::HOST_PASSWORD, names::HOST_PASSWORD_EYE);
        let field = draw_secret(names, &self.password, on_eye, drawn, window, cx);
        let error = self.error.clone();
        let error = error.map(|error| (names::HOST_PASSWORD_ERROR, error));
        form::labeled("Password", field, error, window, cx)
    }

    fn draw_error(&self, window: &Window, cx: &App) -> Option<impl IntoElement + use<>> {
        let error = self.error.clone()?;
        let kind = (Kind::Error, Size::Small);
        Some(Alert::new(names::REFUSED_ERROR, kind, error, "").draw(window, cx))
    }
}

fn line(name: Name, text: impl Into<SharedString>, size: gpui::Pixels) -> Stateful<Div> {
    div()
        .named(name)
        .text_size(size)
        .line_height((size * 1.45).round())
        .child(text.into())
}

impl Filling for RefusedHost {
    fn first_field(&self) -> Option<Entity<TextField>> {
        let field = self.password.field.clone();
        self.refusal.wants_password.then_some(field)
    }

    fn lost_keyboard(&mut self) -> bool {
        std::mem::take(&mut self.lost_keyboard)
    }

    fn title(&self) -> SharedString {
        self.refusal.title.clone().into()
    }

    fn subtitle(&self, _: Sizing, window: &Window, cx: &Context<Self>) -> Option<AnyElement> {
        let host = sheet::subtitle(self.host.clone(), window, cx);
        Some(
            div()
                .named(names::REFUSED_HOST)
                .child(host)
                .into_any_element(),
        )
    }

    fn body(
        &mut self,
        sizing: Sizing,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let theme = cx.theme();
        let (colors, sizes) = (&theme.colors, &theme.font_sizes);
        let description = self.refusal.description.map(|text| {
            line(names::REFUSED_DESCRIPTION, text, sizes.base).text_color(colors.foreground_muted)
        });
        let from_host = self.refusal.from_host.clone().map(|text| {
            div()
                .bg(colors.surface2)
                .rounded(radius::LG)
                .border_1()
                .border_color(colors.border)
                .p_3()
                .child(line(names::REFUSED_FROM_HOST, text, sizes.sm).text_color(colors.foreground))
        });
        let wants_password = self.refusal.wants_password;
        let field = wants_password.then(|| self.draw_field(sizing, window, cx));
        let error = if wants_password {
            None
        } else {
            self.draw_error(window, cx)
        };
        div()
            .flex()
            .flex_col()
            .gap_4()
            .children(description)
            .children(from_host)
            .children(field)
            .children(error)
    }

    fn footer(
        &mut self,
        sizing: Sizing,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let (name, label) = match self.refusal.wants_password {
            true => (names::REFUSED_SUBMIT, "Connect"),
            false => (names::REFUSED_RETRY, "Retry"),
        };
        let label = if self.is_trying {
            "Connecting..."
        } else {
            label
        };
        let draw = |button: TextButton| {
            let button = match sizing {
                Sizing::Pointer => button.small(),
                Sizing::Touch => button,
            };
            button.disabled(self.is_trying).draw(sizing, window, cx)
        };
        let dismiss = TextButton::new(names::REFUSED_DISMISS, "Dismiss", Look::Second);
        let submit = TextButton::new(name, label, Look::Main);
        let dismiss = draw(dismiss).on_click(Box::new(cx.listener(|own, _, _, cx| {
            cx.emit(Reply::Dismiss);
            own.finish(cx);
        })));
        let submit = draw(submit).on_click(Box::new(cx.listener(|own, _, _, cx| own.submit(cx))));
        div()
            .flex()
            .gap_3()
            .child(dismiss.flex_1())
            .child(submit.flex_1())
    }

    fn may_close(&self) -> bool {
        !self.is_trying
    }

    /// By its corner, by a key or beside it.
    fn close(&mut self, _: &mut Window, cx: &mut Context<Self>) -> bool {
        if self.may_close() {
            cx.emit(Reply::Dismiss);
        }
        self.may_close()
    }
}
