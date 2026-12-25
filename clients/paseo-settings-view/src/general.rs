//! What is about the whole app.
//!
//! Not there yet: other languages, and plugins with the question before one runs. In Paseo's
//! desktop app there are also the other apps that links may open.

use gpui::prelude::*;
use gpui::{Context, Div, EventEmitter, Window};
use paseo_ui::card::{Room, row, rows, section};
use paseo_ui::dropdown::dropdown;
use paseo_ui::layout::Sizing;
use paseo_ui::names::Named;
use paseo_ui::switch::switch;
use paseo_ui::text_button::{Look, TextButton};
use paseo_ui::theme::ActiveTheme;

use crate::names;

/// The person wants to see the first setup once more.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SetupAgain;

pub(crate) struct General {
    /// Without a host, there is nothing to set up.
    has_hosts: bool,
    sizing: Sizing,
}

impl EventEmitter<SetupAgain> for General {}

impl General {
    pub(crate) const fn new() -> Self {
        Self {
            has_hosts: false,
            sizing: Sizing::Pointer,
        }
    }

    /// Call it before each time it is drawn.
    pub(crate) const fn fit(&mut self, has_hosts: bool, sizing: Sizing) {
        (self.has_hosts, self.sizing) = (has_hosts, sizing);
    }

    fn row(
        &self,
        texts: (&'static str, &'static str),
        control: impl IntoElement,
        window: &Window,
        cx: &Context<Self>,
    ) -> Div {
        let (title, hint) = texts;
        row(
            (title.into(), Some(hint.into())),
            (control.into_any_element(), Room::Own),
            self.sizing,
            cx.theme(),
            window,
        )
    }

    fn setup(&self, window: &Window, cx: &Context<Self>) -> Div {
        let button = TextButton::new(names::SETUP_AGAIN, "Show", Look::Second);
        let button = button.disabled(!self.has_hosts);
        let button = button.draw(self.sizing, window, cx);
        let show = cx.listener(|_, _, _, cx| cx.emit(SetupAgain));
        let button = button.when(self.has_hosts, |button| button.on_click(Box::new(show)));
        let texts = ("Setup", "Run the welcome guide again");
        self.row(texts, button, window, cx)
    }
}

impl Render for General {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let title = "Language";
        let name = names::select("language");
        let language = dropdown(name, title, "System", self.sizing, window, cx).disabled(true);
        let language = self.row((title, "App language"), language, window, cx);
        // As in Paseo, a phone app is set up from a computer.
        let setup = (!cfg!(target_os = "ios")).then(|| self.setup(window, cx));
        let title = "Run plugins without asking";
        let name = names::RUN_PLUGINS;
        let plugins = switch(name, title, false, None, self.sizing, window, cx);
        let hint = "Any connected host can run plugin code inside Paseo and reach your other hosts";
        let plugins = self.row((title, hint), plugins, window, cx);
        let plugins = plugins.named(names::RUN_PLUGINS_ROW);
        let all = [Some(language), setup].into_iter().flatten();
        let all: Vec<_> = all
            .map(IntoElement::into_any_element)
            .chain([plugins.into_any_element()])
            .collect();
        let theme = cx.theme();
        section("General", rows(all, theme), theme, window)
    }
}
