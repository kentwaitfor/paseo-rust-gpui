//! The fields of the form. Each way to say where a daemon is has its own, and they begin anew when
//! the user goes to the other way.

use std::ops::Range;

use gpui::prelude::*;
use gpui::{
    App, Div, Entity, MouseDownEvent, Role, SharedString, TextInputAction, Window, div, px,
};
use paseo_hosts::{DirectConnection, DirectForm, DirectUri, Prompt};
use paseo_ui::control::{Control, Press, Ring};
use paseo_ui::font::lines;
use paseo_ui::form;
use paseo_ui::icon::Icon;
use paseo_ui::layout::Sizing;
use paseo_ui::names::{Name, Named};
use paseo_ui::text_field::{Help, Kind, TextField};
use paseo_ui::theme::{ActiveTheme, icon, radius};

use crate::names;

/// Which field something happened in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Which {
    Host,
    Port,
    Password,
    Uri,
    Prompt,
}

pub(crate) enum Fields {
    Form {
        host: Place,
        port: Place,
        password: Secret,
    },
    Uri {
        uri: Entity<TextField>,
        prompt: Option<Secret>,
    },
}

/// A field in which an address can be pasted over everything.
pub(crate) struct Place {
    pub(crate) field: Entity<TextField>,
    /// What was selected before the text changed, in units of UTF-16.
    pub(crate) selection: Range<usize>,
}

pub(crate) struct Secret {
    pub(crate) field: Entity<TextField>,
    is_revealed: bool,
}

impl Place {
    fn new(field: Entity<TextField>, cx: &App) -> Self {
        let mut place = Self {
            field,
            selection: 0..0,
        };
        place.look(cx);
        place
    }

    /// Remembers what is selected now, and says what was before.
    pub(crate) fn look(&mut self, cx: &App) -> Range<usize> {
        let field = self.field.read(cx);
        let units = |at: usize| field.text()[..at].encode_utf16().count();
        let Range { start, end } = field.selection();
        std::mem::replace(&mut self.selection, units(start)..units(end))
    }

    fn show(&mut self, text: &str, window: &Window, cx: &mut App) {
        show(&self.field, text, window, cx);
        self.look(cx);
    }
}

fn show(field: &Entity<TextField>, text: &str, window: &Window, cx: &mut App) {
    if field.read(cx).text() != text {
        field.update(cx, |field, cx| field.set_text(text, window, cx));
    }
}

impl Secret {
    /// Only the user reveals and hides it.
    pub(crate) fn turn(&mut self, cx: &mut App) {
        self.is_revealed = !self.is_revealed;
        let kind = Kind::Secret {
            is_revealed: self.is_revealed,
        };
        self.field.update(cx, |field, cx| field.set_kind(kind, cx));
    }
}

/// Makes a field: which one, its name, what a screen reader calls it, what it says while it is
/// empty, and its text.
pub(crate) fn text_field(
    (name, label, placeholder): (Name, &'static str, &'static str),
    kind: Kind,
    action: TextInputAction,
    text: &str,
    window: &mut Window,
    cx: &mut App,
) -> Entity<TextField> {
    let help = Help {
        knows_words: false,
        action,
    };
    cx.new(|cx| {
        let mut field = TextField::new(name, label, kind, window, cx)
            .help(help)
            .clear_placeholder();
        field.set_placeholder(placeholder, cx);
        field.set_text(text, window, cx);
        field
    })
}

pub(crate) fn secret(
    texts: (Name, &'static str, &'static str),
    text: &str,
    window: &mut Window,
    cx: &mut App,
) -> Secret {
    let kind = Kind::Secret { is_revealed: false };
    Secret {
        field: text_field(texts, kind, TextInputAction::Done, text, window, cx),
        is_revealed: false,
    }
}

fn prompt_field(prompt: &Prompt, window: &mut Window, cx: &mut App) -> Secret {
    let texts = (names::PROMPT, "Host password", "Host password");
    secret(texts, &prompt.password, window, cx)
}

impl Fields {
    pub(crate) fn new(input: &DirectConnection, window: &mut Window, cx: &mut App) -> Self {
        match input {
            DirectConnection::Form(form) => {
                let host = text_field(
                    (names::HOST, "Host", "localhost"),
                    Kind::Line,
                    TextInputAction::Next,
                    &form.host,
                    window,
                    cx,
                );
                let port = text_field(
                    (names::PORT, "Port", "6767"),
                    Kind::Line,
                    TextInputAction::Done,
                    &form.port,
                    window,
                    cx,
                );
                let texts = (names::PASSWORD, "Password", "Optional");
                Self::Form {
                    host: Place::new(host, cx),
                    port: Place::new(port, cx),
                    password: secret(texts, &form.password, window, cx),
                }
            }
            DirectConnection::Uri(DirectUri { uri, prompt }) => {
                let texts = (
                    names::URI,
                    "Connection URI",
                    "tcp://localhost:6767?ssl=true",
                );
                Self::Uri {
                    uri: text_field(texts, Kind::Line, TextInputAction::Done, uri, window, cx),
                    prompt: prompt
                        .as_ref()
                        .map(|prompt| prompt_field(prompt, window, cx)),
                }
            }
        }
    }

    pub(crate) fn all(&self) -> Vec<(Which, Entity<TextField>)> {
        match self {
            Self::Form {
                host,
                port,
                password,
            } => vec![
                (Which::Host, host.field.clone()),
                (Which::Port, port.field.clone()),
                (Which::Password, password.field.clone()),
            ],
            Self::Uri { uri, prompt } => {
                let prompt = prompt.iter().map(|it| (Which::Prompt, it.field.clone()));
                [(Which::Uri, uri.clone())]
                    .into_iter()
                    .chain(prompt)
                    .collect()
            }
        }
    }

    pub(crate) fn first(&self) -> &Entity<TextField> {
        match self {
            Self::Form { host, .. } => &host.field,
            Self::Uri { uri, .. } => uri,
        }
    }

    pub(crate) fn secret(&mut self) -> Option<&mut Secret> {
        match self {
            Self::Form { password, .. } => Some(password),
            Self::Uri { prompt, .. } => prompt.as_mut(),
        }
    }

    /// Writes what the input became into the fields that say something else. The result is a field
    /// that is new. None if the input has other fields than these.
    pub(crate) fn follow(
        &mut self,
        input: &DirectConnection,
        window: &mut Window,
        cx: &mut App,
    ) -> Option<Option<Entity<TextField>>> {
        match (self, input) {
            (
                Self::Form {
                    host,
                    port,
                    password,
                },
                DirectConnection::Form(form),
            ) => {
                host.show(&form.host, window, cx);
                port.show(&form.port, window, cx);
                show(&password.field, &form.password, window, cx);
                Some(None)
            }
            (Self::Uri { uri, prompt: field }, DirectConnection::Uri(input)) => {
                show(uri, &input.uri, window, cx);
                match (&input.prompt, &field) {
                    (Some(prompt), None) => {
                        let secret = prompt_field(prompt, window, cx);
                        let new = secret.field.clone();
                        *field = Some(secret);
                        Some(Some(new))
                    }
                    (None, _) => {
                        *field = None;
                        Some(None)
                    }
                    (Some(_), Some(_)) => Some(None),
                }
            }
            _ => None,
        }
    }
}

/// How the fields are drawn.
#[derive(Clone, Copy)]
pub(crate) struct Drawn {
    pub(crate) sizing: Sizing,
    /// Whether they are lower than usual under a mouse.
    pub(crate) is_small: bool,
    pub(crate) is_disabled: bool,
    /// What was typed can't be taken.
    pub(crate) is_wrong: bool,
}

type PressDown = Box<dyn Fn(&MouseDownEvent, &mut Window, &mut App)>;

/// What the parts of the form do when they are pressed.
pub(crate) struct Presses {
    pub(crate) tls: Press,
    /// Before the press takes the focus from another field.
    pub(crate) tls_down: PressDown,
    pub(crate) eye: Press,
}

pub(crate) fn draw_form(
    form: &DirectForm,
    [host, port]: [&Place; 2],
    password: &Secret,
    presses: Presses,
    drawn: Drawn,
    window: &Window,
    cx: &App,
) -> Div {
    let field = |label: &'static str, field: &Entity<TextField>, name: Name| {
        labelled(label.into(), window, cx).child(form::field(
            Name::of(name.as_str(), "container"),
            field,
            form::State::disabled(drawn.is_disabled),
            drawn.sizing,
            window,
            cx,
        ))
    };
    let place = div()
        .flex()
        .gap_3()
        .child(field("Host", &host.field, names::HOST).flex_1().min_w_0())
        .child(
            field("Port", &port.field, names::PORT)
                .w(px(112.))
                .flex_none(),
        );
    div()
        .flex()
        .flex_col()
        .gap_4()
        .child(place)
        .child(div().capture_any_mouse_down(presses.tls_down).child(tls(
            form.use_tls,
            presses.tls,
            drawn,
            window,
            cx,
        )))
        .child(labelled("Password".into(), window, cx).child(draw_secret(
            (names::PASSWORD, names::PASSWORD_EYE),
            password,
            presses.eye,
            drawn,
            window,
            cx,
        )))
}

pub(crate) fn draw_uri(
    uri: &Entity<TextField>,
    prompt: Option<(&Prompt, &Secret)>,
    on_eye: Press,
    drawn: Drawn,
    window: &Window,
    cx: &App,
) -> Div {
    let frame = Name::of(names::URI.as_str(), "container");
    let field = form::field(
        frame,
        uri,
        form::State::disabled(drawn.is_disabled),
        drawn.sizing,
        window,
        cx,
    );
    let prompt = prompt.map(|(prompt, secret)| {
        let label = format!("Password for {}", prompt.host);
        labelled(label.into(), window, cx).child(draw_secret(
            (names::PROMPT, names::PROMPT_EYE),
            secret,
            on_eye,
            drawn,
            window,
            cx,
        ))
    });
    div()
        .flex()
        .flex_col()
        .gap_4()
        .child(labelled("Connection URI".into(), window, cx).child(field))
        .children(prompt)
}

/// A label with room for its field below.
pub(crate) fn labelled(label: SharedString, window: &Window, cx: &App) -> Div {
    div()
        .flex()
        .flex_col()
        .gap_2()
        .child(text(window, cx).child(label))
}

pub(crate) fn text(window: &Window, cx: &App) -> Div {
    let theme = cx.theme();
    let size = theme.font_sizes.base;
    div()
        .text_size(size)
        .line_height(lines(window).0)
        .text_color(theme.colors.foreground_muted)
}

/// A field with an eye that shows what it hides.
pub(crate) fn draw_secret(
    (name, eye): (Name, Name),
    secret: &Secret,
    on_eye: Press,
    drawn: Drawn,
    window: &Window,
    cx: &App,
) -> impl IntoElement {
    let theme = cx.theme();
    let highlight = theme.colors.interaction_highlight;
    let is_small = drawn.is_small && drawn.sizing == Sizing::Pointer;
    // The eye, how far it goes beyond the line of text, and the room after it.
    let (size, beyond, edge, drawing) = match drawn.sizing {
        Sizing::Pointer if is_small => (px(20.), px(1.5), px(6.), icon::XS),
        Sizing::Pointer => (px(24.), px(2.), px(8.), icon::SM),
        // It is as high as the field with its line.
        Sizing::Touch => (px(44.), px(2.), px(0.), icon::SM),
    };
    let (glyph, label) = if secret.is_revealed {
        (Icon::EyeOff, "Hide password")
    } else {
        (Icon::Eye, "Show password")
    };
    let button = div()
        .named(eye.clone())
        .role(Role::Button)
        .aria_label(label)
        .size(size)
        .flex_none()
        .my(-beyond)
        .flex()
        .items_center()
        .justify_center()
        .rounded(radius::MD)
        .when(!drawn.is_disabled, |button| {
            button
                .hover(move |style| style.bg(highlight))
                .active(move |style| style.bg(highlight))
        })
        // The field would take the focus back.
        .on_mouse_down(gpui::MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .child(
            glyph
                .draw(drawing, drawn.sizing)
                .text_color(theme.colors.foreground_muted),
        );
    let mut eye = Control::new(eye, button, Ring::Around(radius::MD));
    if !drawn.is_disabled {
        eye = eye.on_click(on_eye);
    }
    let frame = Name::of(name.as_str(), "container");
    let state = match drawn.is_wrong {
        true => form::State::Wrong,
        false => form::State::disabled(drawn.is_disabled),
    };
    let field = if is_small {
        form::small_field
    } else {
        form::field
    };
    field(frame, &secret.field, state, drawn.sizing, window, cx)
        .gap_2()
        .pr(edge)
        .child(eye)
}

fn tls(is_on: bool, on_press: Press, drawn: Drawn, window: &Window, cx: &App) -> Control {
    let theme = cx.theme();
    let colors = &theme.colors;
    let check = Icon::Check
        .draw(icon::SM, drawn.sizing)
        .text_color(colors.accent_foreground);
    let mark = div()
        .size(px(22.))
        .flex_none()
        .flex()
        .items_center()
        .justify_center()
        .rounded(radius::SM)
        .border_1()
        .map(|mark| {
            if is_on {
                mark.bg(colors.accent)
                    .border_color(colors.accent)
                    .child(div().named(names::TLS_CHECKED).child(check))
            } else {
                mark.border_color(colors.border)
            }
        });
    let row = div()
        .named(names::TLS)
        .role(Role::CheckBox)
        .aria_label("Use SSL")
        .aria_toggled(if is_on {
            gpui::Toggled::True
        } else {
            gpui::Toggled::False
        })
        .flex()
        .items_center()
        .gap_3()
        .child(mark)
        .child(
            text(window, cx)
                .font_weight(gpui::FontWeight::MEDIUM)
                .child("Use SSL"),
        );
    let row = Control::new(names::TLS, row, Ring::Around(px(0.)));
    if drawn.is_disabled {
        row
    } else {
        row.on_click(on_press)
    }
}
