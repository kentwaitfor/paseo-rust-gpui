//! The form for a link that pairs the app with a daemon.

use gpui::prelude::*;
use gpui::{
    Context, Entity, EventEmitter, Focusable, SharedString, Subscription, TextInputAction, Window,
    div,
};
use paseo_hosts::{Pairing, Refusal};
use paseo_ui::form;
use paseo_ui::icon::Icon;
use paseo_ui::layout::Sizing;
use paseo_ui::names::{Name, Named};
use paseo_ui::sheet::{Done, Filling};
use paseo_ui::text_button::{Look, TextButton};
use paseo_ui::text_field::{Kind, TextField, TextFieldEvent};
use paseo_ui::theme::ActiveTheme;

use crate::fields::{Drawn, Secret, draw_secret, labelled, secret, text, text_field};
use crate::refusal::{LINK, draw_refusal};
use crate::{Back, Connect, Connecting, names};

pub struct PairLink {
    pairing: Pairing,
    link: Entity<TextField>,
    password: Option<(Secret, Subscription)>,
    is_connecting: bool,
    failure: Option<SharedString>,
    refusal: Option<Refusal>,
    _link: Subscription,
}

impl EventEmitter<Connect> for PairLink {}
impl EventEmitter<Back> for PairLink {}
impl EventEmitter<Done> for PairLink {}

impl PairLink {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let texts = (
            names::LINK,
            "Pairing link",
            "https://app.paseo.sh/#offer=...",
        );
        let link = text_field(texts, Kind::Line, TextInputAction::Done, "", window, cx);
        // The sheet takes the keyboard when it opens.
        let field = link.downgrade();
        window.defer(cx, move |window, cx| {
            // It may be closed again.
            let _ = field.update(cx, |field, cx| field.focus(window, cx));
        });
        Self {
            _link: cx.subscribe_in(&link, window, |form, field, event, _, cx| match event {
                TextFieldEvent::Changed => {
                    let text = field.read(cx).text().to_owned();
                    form.edit(text, cx);
                }
                TextFieldEvent::Focused | TextFieldEvent::Blurred => cx.notify(),
                _ => {}
            }),
            link,
            pairing: Pairing::default(),
            password: None,
            is_connecting: false,
            failure: None,
            refusal: None,
        }
    }

    fn edit(&mut self, text: String, cx: &mut Context<Self>) {
        if self.pairing.edit(text) {
            self.password = None;
            self.failure = None;
            self.refusal = None;
        }
        cx.notify();
    }

    fn ask_for_password(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.pairing.wants_password() {
            self.password = None;
            return;
        }
        if self.password.is_some() {
            return;
        }
        let texts = (names::LINK_PASSWORD, "Host password", "Host password");
        let secret = secret(texts, "", window, cx);
        let heard = cx.subscribe(&secret.field, |form, field, event, cx| match event {
            TextFieldEvent::Changed => form.pairing.answer(field.read(cx).text()),
            TextFieldEvent::Focused | TextFieldEvent::Blurred => cx.notify(),
            _ => {}
        });
        secret.field.read(cx).focus_handle(cx).focus(window, cx);
        self.password = Some((secret, heard));
    }

    fn set_connecting(&mut self, is_connecting: bool, cx: &mut Context<Self>) {
        self.is_connecting = is_connecting;
        cx.notify();
    }

    fn connect(&mut self, cx: &mut Context<Self>) {
        match self.pairing.target() {
            Ok(target) => {
                self.failure = None;
                self.refusal = None;
                self.set_connecting(true, cx);
                cx.emit(Connect(target));
            }
            Err(why) => {
                self.failure = Some(why.to_string().into());
                cx.notify();
            }
        }
    }
}

impl Connecting for PairLink {
    const NAME: Name = names::PAIR;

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

    fn refuse(&mut self, refusal: Refusal, window: &mut Window, cx: &mut Context<Self>) {
        self.pairing.ask_for_password(refusal.wants_password);
        self.ask_for_password(window, cx);
        self.refusal = Some(refusal);
        self.set_connecting(false, cx);
    }
}

impl Filling for PairLink {
    /// It may first ask whether to trust a pairing link.
    const STAYS_BEHIND: bool = true;

    fn title(&self) -> SharedString {
        "Paste pairing link".into()
    }

    fn body(
        &mut self,
        sizing: Sizing,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let small = cx.theme().font_sizes.sm;
        let state = if self.failure.is_some() {
            form::State::Wrong
        } else {
            form::State::Usual
        };
        let frame = Name::of(names::LINK.as_str(), "container");
        let failure = self.failure.clone().map(|failure| {
            div()
                .named(names::LINK_FAILURE)
                .text_size(small)
                .line_height((small * 1.4).round())
                .text_color(form::WRONG)
                .child(failure)
        });
        let link = labelled("Pairing link".into(), window, cx)
            .child(form::field(frame, &self.link, state, sizing, window, cx))
            .children(failure);
        let refusal = self.refusal.as_ref();
        let refusal = refusal.map(|refusal| draw_refusal(refusal, LINK, sizing, window, cx));
        let password = self.password.as_ref().map(|(secret, _)| {
            let on_eye = Box::new(cx.listener(|form, _, _, cx| {
                if let Some((secret, _)) = &mut form.password {
                    secret.turn(cx);
                }
                cx.notify();
            }));
            let drawn = Drawn {
                is_small: false,
                is_wrong: false,
                sizing,
                is_disabled: false,
            };
            let label = format!("Password for {}", self.pairing.host());
            labelled(label.into(), window, cx).child(draw_secret(
                (names::LINK_PASSWORD, names::LINK_PASSWORD_EYE),
                secret,
                on_eye,
                drawn,
                window,
                cx,
            ))
        });
        let label = if self.is_connecting {
            "Pairing..."
        } else {
            "Pair"
        };
        let cancel = TextButton::new(names::LINK_CANCEL, "Cancel", Look::Second)
            .disabled(self.is_connecting)
            .draw(sizing, window, cx);
        let pair = TextButton::new(names::LINK_SUBMIT, label, Look::Main)
            .icon(Icon::Chain)
            .disabled(self.is_connecting)
            .draw(sizing, window, cx);
        let buttons = div()
            .flex()
            .gap_3()
            .mt_2()
            .child(
                cancel
                    .on_click(Box::new(cx.listener(|_, _, _, cx| {
                        cx.emit(Done);
                        cx.emit(Back);
                    })))
                    .flex_1(),
            )
            .child(
                pair.on_click(Box::new(cx.listener(|form, _, _, cx| form.connect(cx))))
                    .flex_1(),
            );
        div()
            .flex()
            .flex_col()
            .gap_4()
            .child(text(window, cx).child("Paste the pairing link from your server."))
            .child(link)
            .children(refusal)
            .children(password)
            .child(buttons)
    }

    fn has_footer(&self) -> bool {
        false
    }

    fn may_close(&self) -> bool {
        !self.is_connecting
    }
}
