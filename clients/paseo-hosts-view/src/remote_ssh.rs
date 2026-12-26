//! The form for a daemon that SSH leads to.

use gpui::prelude::*;
use gpui::{
    Context, Div, Entity, EventEmitter, SharedString, Subscription, TextInputAction, Window, div,
};
use paseo_hosts::{Password, Refusal, RemoteSsh, Target};
use paseo_ui::font::lines;
use paseo_ui::form;
use paseo_ui::icon::Icon;
use paseo_ui::layout::Sizing;
use paseo_ui::names::{Name, Named};
use paseo_ui::sheet::{Done, Filling};
use paseo_ui::text_button::{Look, TextButton};
use paseo_ui::text_field::{Kind, TextField, TextFieldEvent};
use paseo_ui::theme::ActiveTheme;

use crate::fields::{Drawn, Secret, draw_secret, labelled, secret, text_field};
use crate::refusal::{SSH, draw_refusal};
use crate::{Back, Connect, Connecting, names};

pub struct AddRemoteSsh {
    machine: Entity<TextField>,
    password: Secret,
    is_connecting: bool,
    failure: Option<SharedString>,
    refusal: Option<Refusal>,
    _heard: [Subscription; 2],
}

impl EventEmitter<Connect> for AddRemoteSsh {}
impl EventEmitter<Back> for AddRemoteSsh {}
impl EventEmitter<Done> for AddRemoteSsh {}

impl AddRemoteSsh {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let texts = (names::SSH_HOST, "SSH host", "ssh://user@host");
        let machine = text_field(texts, Kind::Line, TextInputAction::Done, "", window, cx);
        let texts = (names::SSH_PASSWORD, "Daemon password", "Optional");
        let password = secret(texts, "", window, cx);
        let heard = [&machine, &password.field].map(|field| {
            cx.subscribe_in(field, window, |form, _, event, window, cx| match event {
                TextFieldEvent::Return => {
                    form.connect(cx);
                    window.blur(cx);
                }
                TextFieldEvent::Focused | TextFieldEvent::Blurred => cx.notify(),
                _ => {}
            })
        });
        Self {
            machine,
            password,
            is_connecting: false,
            failure: None,
            refusal: None,
            _heard: heard,
        }
    }

    fn set_connecting(&mut self, is_connecting: bool, cx: &mut Context<Self>) {
        self.is_connecting = is_connecting;
        for field in [&self.machine, &self.password.field] {
            field.update(cx, |field, cx| field.set_disabled(is_connecting, cx));
        }
        cx.notify();
    }

    fn connect(&mut self, cx: &mut Context<Self>) {
        if self.is_connecting {
            return;
        }
        match self.machine.read(cx).text().parse::<RemoteSsh>() {
            Ok(way) => {
                let password = Password::new(self.password.field.read(cx).text());
                self.failure = None;
                self.refusal = None;
                self.set_connecting(true, cx);
                cx.emit(Connect(Target::Ssh { way, password }));
            }
            Err(why) => {
                self.failure = Some(why.to_string().into());
                cx.notify();
            }
        }
    }

    fn machine(&self, drawn: Drawn, window: &Window, cx: &Context<Self>) -> Div {
        let small = cx.theme().font_sizes.sm;
        let failure = self.failure.clone().map(|failure| {
            div()
                .named(names::SSH_FAILURE)
                .text_size(small)
                .line_height((small * 1.4).round())
                .text_color(form::WRONG)
                .child(failure)
        });
        let frame = Name::of(names::SSH_HOST.as_str(), "container");
        let state = form::State::disabled(drawn.is_disabled);
        labelled("SSH host".into(), window, cx)
            .child(form::field(
                frame,
                &self.machine,
                state,
                drawn.sizing,
                window,
                cx,
            ))
            .children(failure)
    }

    fn password(&self, drawn: Drawn, window: &Window, cx: &Context<Self>) -> Div {
        let on_eye = Box::new(cx.listener(|form, _, _, cx| {
            form.password.turn(cx);
            cx.notify();
        }));
        labelled("Daemon password".into(), window, cx).child(draw_secret(
            (names::SSH_PASSWORD, names::SSH_PASSWORD_EYE),
            &self.password,
            on_eye,
            drawn,
            window,
            cx,
        ))
    }

    fn buttons(&self, sizing: Sizing, window: &Window, cx: &Context<Self>) -> Div {
        let label = if self.is_connecting {
            "Connecting..."
        } else {
            "Connect"
        };
        let cancel = TextButton::new(names::SSH_CANCEL, "Cancel", Look::Second)
            .disabled(self.is_connecting)
            .draw(sizing, window, cx)
            .on_click(Box::new(cx.listener(|_, _, _, cx| {
                cx.emit(Done);
                cx.emit(Back);
            })));
        let connect = TextButton::new(names::SSH_SUBMIT, label, Look::Second)
            .icon(Icon::Terminal)
            .disabled(self.is_connecting)
            .draw(sizing, window, cx)
            .on_click(Box::new(cx.listener(|form, _, _, cx| form.connect(cx))));
        div()
            .flex()
            .gap_3()
            .mt_2()
            .child(cancel.flex_1())
            .child(connect.flex_1())
    }
}

impl Connecting for AddRemoteSsh {
    const NAME: Name = names::REMOTE_SSH;

    fn succeed(&mut self, cx: &mut Context<Self>) {
        self.set_connecting(false, cx);
        cx.emit(Done);
    }

    fn cancel(&mut self, cx: &mut Context<Self>) {
        self.set_connecting(false, cx);
    }

    fn fail(&mut self, what: impl Into<SharedString>, cx: &mut Context<Self>) {
        self.failure = Some(what.into());
        self.set_connecting(false, cx);
    }

    fn refuse(&mut self, refusal: Refusal, _: &mut Window, cx: &mut Context<Self>) {
        self.refusal = Some(refusal);
        self.set_connecting(false, cx);
    }
}

impl Filling for AddRemoteSsh {
    fn title(&self) -> SharedString {
        "Remote SSH".into()
    }

    fn body(
        &mut self,
        sizing: Sizing,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let theme = cx.theme();
        let about = div()
            .text_size(theme.font_sizes.sm)
            .line_height(lines(window).1)
            .text_color(theme.colors.foreground_muted)
            .child("Connect to a Paseo daemon running on the remote host.");
        let drawn = || Drawn {
            is_small: false,
            is_wrong: false,
            sizing,
            is_disabled: self.is_connecting,
        };
        let refusal = self.refusal.as_ref();
        let refusal = refusal.map(|refusal| draw_refusal(refusal, SSH, sizing, window, cx));
        div()
            .flex()
            .flex_col()
            .gap_4()
            .child(about)
            .child(self.machine(drawn(), window, cx))
            .child(self.password(drawn(), window, cx))
            .children(refusal)
            .child(self.buttons(sizing, window, cx))
    }

    fn has_footer(&self) -> bool {
        false
    }

    fn may_close(&self) -> bool {
        !self.is_connecting
    }
}
