//! Asks before a pairing link may add a daemon or change the way to a known one.

use gpui::prelude::*;
use gpui::{Context, EventEmitter, SharedString, Window, div};
use paseo_hosts::{About, Question};
use paseo_ui::card::{self, Room, line, rows, text_name};
use paseo_ui::layout::Sizing;
use paseo_ui::names::{Name, Named};
use paseo_ui::sheet::{Done, Filling};
use paseo_ui::text_button::{Look, TextButton};
use paseo_ui::theme::ActiveTheme;

use crate::names;

const NEW: &str = "This host will be able to run code in this app and reach your other connected hosts. Only connect if you recognize it.";
const CHANGED: &str = "This link changes how you connect to this host. The host will be able to run code in this app and reach your other connected hosts. Only connect if you recognize it.";
const PASSWORD: &str = "Replacing the identity clears any saved password for this host. Only continue if you reset this host yourself.";

/// The user agreed. Whoever closes the sheet in another way did not.
pub struct Trusted;

/// Shows a [`Question`].
pub struct Trust(pub Question);

impl EventEmitter<Trusted> for Trust {}
impl EventEmitter<Done> for Trust {}

impl Trust {
    fn text(&self) -> SharedString {
        match &self.0.about {
            About::NewHost => NEW.into(),
            About::ChangedConnection { .. } => CHANGED.into(),
            About::KeyChanged { label, .. } => format!(
                "This link uses the same host ID as “{label}”, but a different encryption key. This happens if you reset Paseo on that machine, or if someone is trying to impersonate your host."
            )
            .into(),
        }
    }

    /// What the user can compare.
    fn details(&self) -> Vec<(&'static str, String)> {
        let Question {
            server_id,
            fingerprint,
            relay,
            about,
        } = &self.0;
        let id = server_id.as_str();
        let saved = |label: &str| {
            if label == id {
                id.to_owned()
            } else {
                format!("{label} ({id})")
            }
        };
        let key = fingerprint.clone();
        let mut details = match about {
            About::NewHost => vec![("Host", id.to_owned()), ("Key fingerprint", key)],
            About::ChangedConnection { label } => {
                vec![("Saved host", saved(label)), ("Key fingerprint", key)]
            }
            About::KeyChanged { label, fingerprint } => vec![
                ("Saved host", saved(label)),
                ("Saved key", fingerprint.clone()),
                ("New key", key),
            ],
        };
        details.push(("Relay", relay.to_string()));
        details
    }

    fn is_other_daemon(&self) -> bool {
        matches!(self.0.about, About::KeyChanged { .. })
    }
}

impl Filling for Trust {
    fn title(&self) -> SharedString {
        if self.is_other_daemon() {
            "Host identity changed".into()
        } else {
            "Connect to this host?".into()
        }
    }

    fn body(
        &mut self,
        sizing: Sizing,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let is_other_daemon = self.is_other_daemon();
        let theme = cx.theme();
        let size = theme.font_sizes.base;
        let text = |name: Name, text: SharedString| {
            div()
                .named(name)
                .text_size(size)
                .line_height(line(size, window))
                .text_color(theme.colors.foreground_muted)
                .child(text)
        };
        let nothing = || (div().into_any_element(), Room::Own);
        let details = self.details().into_iter().map(|(label, value)| {
            let texts = (label.into(), Some(value.into()));
            card::row(texts, nothing(), sizing, theme, window)
        });
        let details = rows(details, theme);
        let why = text(text_name("trust"), self.text());
        let password = is_other_daemon.then(|| text(text_name("password"), PASSWORD.into()));
        // The one that the user should rather press stands out.
        let (cancels, connects, label) = if is_other_daemon {
            (Look::Main, Look::Danger, "Replace host identity")
        } else {
            (Look::Second, Look::Main, "Connect")
        };
        let cancel = TextButton::new(names::TRUST_CANCEL, "Cancel", cancels)
            .draw(sizing, window, cx)
            .on_click(Box::new(cx.listener(|_, _, _, cx| cx.emit(Done))));
        let connect = TextButton::new(names::TRUST_CONNECT, label, connects)
            .draw(sizing, window, cx)
            .on_click(Box::new(cx.listener(|_, _, _, cx| {
                cx.emit(Trusted);
                cx.emit(Done);
            })));
        let mut buttons = [cancel.flex_1(), connect.flex_1()];
        if is_other_daemon {
            buttons.reverse();
        }
        let buttons = div().mt_4().flex().items_center().gap_2().children(buttons);
        div()
            .flex()
            .flex_col()
            .gap_4()
            .child(why)
            .child(details)
            .children(password)
            .child(buttons)
    }

    fn has_footer(&self) -> bool {
        false
    }
}
