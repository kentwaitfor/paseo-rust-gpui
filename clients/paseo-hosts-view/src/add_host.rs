//! The form for a direct connection to a daemon.

use gpui::prelude::*;
use gpui::{
    AnyElement, Context, EventEmitter, Focusable, Pixels, SharedString, Subscription, Window,
    canvas, div,
};
use paseo_hosts::{DirectConnection, Edit, Mode, Refusal};
use paseo_ui::control::Tooltip;
use paseo_ui::floating::Side;
use paseo_ui::font::lines;
use paseo_ui::icon::Icon;
use paseo_ui::layout::Sizing;
use paseo_ui::names::{Name, Named};
use paseo_ui::pointer::Pointer;
use paseo_ui::segments::{Segment, segments};
use paseo_ui::sheet::{Done, Filling};
use paseo_ui::text_button::{Look, TextButton};
use paseo_ui::text_field::TextFieldEvent;
use paseo_ui::theme::ActiveTheme;

use crate::fields::{Drawn, Fields, Presses, Which, draw_form, draw_uri};
use crate::refusal::{DIRECT, draw_refusal};
use crate::{Back, Connect, Connecting, names};

enum Failure {
    Said(SharedString),
    Refused(Refusal),
}

pub struct AddHost {
    input: DirectConnection,
    fields: Fields,
    is_connecting: bool,
    failure: Option<Failure>,
    /// The other way is as high as the form, so that the buttons stay where they are.
    form_height: Option<Pixels>,
    /// A field had the focus when the mouse or a finger last came down.
    was_typing: bool,
    /// The press that takes the focus from the host is one on the checkbox, which has to do its own
    /// work first.
    presses_tls: bool,
    heard: Vec<Subscription>,
}

impl EventEmitter<Connect> for AddHost {}
impl EventEmitter<Back> for AddHost {}
impl EventEmitter<Done> for AddHost {}

impl Connecting for AddHost {
    const NAME: Name = names::ADD_HOST;

    fn succeed(&mut self, cx: &mut Context<Self>) {
        self.is_connecting = false;
        cx.emit(Done);
    }

    fn cancel(&mut self, cx: &mut Context<Self>) {
        self.set_connecting(false, cx);
    }

    fn fail(&mut self, what: impl Into<SharedString>, cx: &mut Context<Self>) {
        self.failure = Some(Failure::Said(what.into()));
        self.set_connecting(false, cx);
    }

    /// An address has no field for a password, so one comes if that would
    /// help.
    fn refuse(&mut self, refusal: Refusal, window: &mut Window, cx: &mut Context<Self>) {
        self.set_connecting(false, cx);
        if refusal.wants_password {
            self.change(DirectConnection::ask_for_password, window, cx);
        }
        self.failure = Some(Failure::Refused(refusal));
    }
}

impl AddHost {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let input = DirectConnection::default();
        let mut form = Self {
            fields: Fields::new(&input, window, cx),
            input,
            is_connecting: false,
            failure: None,
            form_height: None,
            was_typing: false,
            presses_tls: false,
            heard: vec![],
        };
        form.listen(window, cx);
        form
    }

    fn set_connecting(&mut self, is_connecting: bool, cx: &mut Context<Self>) {
        self.is_connecting = is_connecting;
        for (_, field) in self.fields.all() {
            field.update(cx, |field, cx| field.set_disabled(is_connecting, cx));
        }
        cx.notify();
    }

    fn listen(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.heard = (self.fields.all().into_iter())
            .map(|(which, field)| {
                cx.subscribe_in(&field, window, move |form, field, event, window, cx| {
                    let text = field.read(cx).text().to_owned();
                    form.hear(which, text, event, window, cx);
                })
            })
            .collect();
    }

    fn hear(
        &mut self,
        which: Which,
        text: String,
        event: &TextFieldEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match event {
            TextFieldEvent::Changed => {
                let edit = Edit::From(self.look(which, cx));
                self.change(
                    |input| match which {
                        Which::Host => input.edit_host(text, &edit),
                        Which::Port => input.edit_port(text, &edit),
                        Which::Password => input.edit_password(text),
                        Which::Uri => input.edit_uri(text),
                        Which::Prompt => input.answer_prompt(text),
                    },
                    window,
                    cx,
                );
            }
            TextFieldEvent::Moved => {
                self.look(which, cx);
            }
            // The others connect.
            TextFieldEvent::Return if which == Which::Host => window.blur(cx),
            TextFieldEvent::Return => self.connect(cx),
            TextFieldEvent::Blurred => {
                if which == Which::Host && !std::mem::take(&mut self.presses_tls) {
                    self.change(DirectConnection::commit_host, window, cx);
                }
                cx.notify();
            }
            TextFieldEvent::Focused => cx.notify(),
            TextFieldEvent::Pasted(_) => {}
        }
    }

    /// What was selected in the field before.
    fn look(&mut self, which: Which, cx: &Context<Self>) -> Option<std::ops::Range<usize>> {
        match (which, &mut self.fields) {
            (Which::Host, Fields::Form { host, .. }) => Some(host.look(cx)),
            (Which::Port, Fields::Form { port, .. }) => Some(port.look(cx)),
            _ => None,
        }
    }

    fn change(
        &mut self,
        change: impl FnOnce(DirectConnection) -> DirectConnection,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.input = change(std::mem::take(&mut self.input));
        match self.fields.follow(&self.input, window, cx) {
            Some(None) => {}
            Some(Some(new)) => {
                self.listen(window, cx);
                new.read(cx).focus_handle(cx).focus(window, cx);
            }
            None => {
                let was_typing = self.was_typing || self.is_typing(window, cx);
                self.fields = Fields::new(&self.input, window, cx);
                self.failure = None;
                self.listen(window, cx);
                // The keyboard of a phone stays if it was there, and doesn't come if it was not.
                if was_typing || !Pointer::of(cx).is_finger() {
                    let first = self.fields.first().clone();
                    first.read(cx).focus_handle(cx).focus(window, cx);
                }
            }
        }
        cx.notify();
    }

    fn is_typing(&self, window: &Window, cx: &Context<Self>) -> bool {
        let fields = self.fields.all();
        (fields.iter()).any(|(_, field)| field.read(cx).focus_handle(cx).is_focused(window))
    }

    fn connect(&mut self, cx: &mut Context<Self>) {
        if self.is_connecting {
            return;
        }
        match self.input.target() {
            Ok(target) => {
                self.failure = None;
                self.set_connecting(true, cx);
                cx.emit(Connect(target));
            }
            Err(why) => self.fail(why.to_string(), cx),
        }
    }

    fn mode(&self, sizing: Sizing, window: &Window, cx: &Context<Self>) -> impl IntoElement {
        let mode = self.input.mode();
        let choose = |mode: Mode| {
            Box::new(cx.listener(move |form, _, window, cx| {
                form.change(|input| input.switch(mode), window, cx);
            }))
        };
        let why_not = (!self.input.can_switch_to_form())
            .then(|| Tooltip::new("Pairing links only work as a URI", Side::Bottom));
        let form = Segment {
            name: names::MODE_FORM,
            label: "Form".into(),
            icon: Some(Icon::Form),
            is_selected: mode == Mode::Form,
            why_not,
            tooltip: None,
            is_disabled: false,
            on_choose: choose(Mode::Form),
        };
        let uri = Segment {
            name: names::MODE_URI,
            label: "URI".into(),
            icon: Some(Icon::Chain),
            is_selected: mode == Mode::Uri,
            why_not: None,
            tooltip: None,
            is_disabled: false,
            on_choose: choose(Mode::Uri),
        };
        segments(names::MODE, [form, uri], sizing, window, cx)
    }

    fn fields(&self, sizing: Sizing, window: &Window, cx: &Context<Self>) -> AnyElement {
        let drawn = Drawn {
            is_small: false,
            sizing,
            is_disabled: self.is_connecting,
            is_wrong: false,
        };
        let on_eye = Box::new(cx.listener(|form, _, _, cx| {
            if let Some(secret) = form.fields.secret() {
                secret.turn(cx);
            }
            cx.notify();
        }));
        match (&self.fields, &self.input) {
            (
                Fields::Form {
                    host,
                    port,
                    password,
                },
                DirectConnection::Form(form),
            ) => {
                let use_tls = !form.use_tls;
                let presses = Presses {
                    tls: Box::new(cx.listener(move |form, _, window, cx| {
                        form.change(|input| input.set_tls(use_tls), window, cx);
                    })),
                    tls_down: Box::new(cx.listener(|form, _, _, _| form.presses_tls = true)),
                    eye: on_eye,
                };
                let own = cx.entity();
                let measure = canvas(
                    move |bounds, _, cx| {
                        own.update(cx, |form, _| form.form_height = Some(bounds.size.height));
                    },
                    |_, (), _, _| {},
                );
                draw_form(form, [host, port], password, presses, drawn, window, cx)
                    .relative()
                    .child(measure.absolute().size_full())
                    .into_any_element()
            }
            (Fields::Uri { uri, prompt }, DirectConnection::Uri(input)) => {
                let prompt = input.prompt.as_ref().zip(prompt.as_ref());
                draw_uri(uri, prompt, on_eye, drawn, window, cx)
                    .when_some(self.form_height, gpui::Styled::min_h)
                    .into_any_element()
            }
            // They change together.
            _ => div().into_any_element(),
        }
    }
}

impl Filling for AddHost {
    /// It may first ask whether to trust a pairing link.
    const STAYS_BEHIND: bool = true;

    /// The usual 65% would cut off the password on a small phone.
    const COVERS: [f32; 2] = [0.8, 0.92];

    fn title(&self) -> SharedString {
        "Direct connection".into()
    }

    fn body(
        &mut self,
        sizing: Sizing,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let theme = cx.theme();
        let failure = self.failure.as_ref().map(|failure| match failure {
            Failure::Said(what) => div()
                .named(names::FAILURE)
                .text_size(theme.font_sizes.base)
                .line_height(lines(window).0)
                .text_color(theme.colors.destructive)
                .child(what.clone())
                .into_any_element(),
            Failure::Refused(refusal) => {
                draw_refusal(refusal, DIRECT, sizing, window, cx).into_any_element()
            }
        });
        div()
            .flex()
            .flex_col()
            .gap_4()
            // Before the press takes the focus.
            .capture_any_mouse_down(cx.listener(|form, _, window, cx| {
                form.was_typing = form.is_typing(window, cx);
                form.presses_tls = false;
            }))
            .child(self.mode(sizing, window, cx))
            .child(self.fields(sizing, window, cx))
            .children(failure)
    }

    fn footer(
        &mut self,
        sizing: Sizing,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let label = if self.is_connecting {
            "Connecting..."
        } else {
            "Connect"
        };
        let cancel = TextButton::new(names::CANCEL, "Cancel", Look::Second)
            .disabled(self.is_connecting)
            .draw(sizing, window, cx);
        let connect = TextButton::new(names::SUBMIT, label, Look::Main)
            .icon(Icon::Link)
            .disabled(self.is_connecting)
            .draw(sizing, window, cx);
        div()
            .flex()
            .gap_3()
            .child(
                cancel
                    .on_click(Box::new(cx.listener(|_, _, _, cx| {
                        cx.emit(Done);
                        cx.emit(Back);
                    })))
                    .flex_1(),
            )
            .child(
                connect
                    .on_click(Box::new(cx.listener(|form, _, _, cx| form.connect(cx))))
                    .flex_1(),
            )
    }

    fn may_close(&self) -> bool {
        !self.is_connecting
    }
}
