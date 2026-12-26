//! What is about the whole app.
//!
//! Not there yet: other languages, and plugins with the question before one runs.

use gpui::prelude::*;
use gpui::{Context, Div, Entity, EventEmitter, SharedString, Stateful, Subscription, Window};
use paseo_ui::card::{Room, row, rows, section};
use paseo_ui::dropdown::dropdown;
use paseo_ui::layout::Sizing;
use paseo_ui::leaving::{ASKS, Leaving};
use paseo_ui::names::Named;
use paseo_ui::switch::switch;
use paseo_ui::text_button::{Look, TextButton};
use paseo_ui::theme::ActiveTheme;
use paseo_ui::toast::{self, Toast};

use crate::names;

/// The person wants to see the first setup once more.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SetupAgain;

pub(crate) struct General {
    /// Without a host, there is nothing to set up.
    has_hosts: bool,
    sizing: Sizing,
    leaving: Entity<Leaving>,
    _leaving: Subscription,
}

impl EventEmitter<SetupAgain> for General {}

impl General {
    pub(crate) fn new(cx: &mut Context<Self>) -> Self {
        let leaving = Leaving::of(cx);
        Self {
            _leaving: cx.observe(&leaving, |_, _, cx| cx.notify()),
            leaving,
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
        texts: (&'static str, impl Into<SharedString>),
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

    /// The other apps that links open without a question.
    fn app_links(&self, window: &Window, cx: &Context<Self>) -> Stateful<Div> {
        let allowed = self.leaving.read(cx).allowed();
        let is_empty = allowed.is_empty();
        let schemes: Vec<_> = allowed.schemes().map(ToString::to_string).collect();
        let hint = if is_empty {
            "Ask before opening custom app links".into()
        } else {
            format!("Always allowed: {}", schemes.join(", "))
        };
        let reset = cx.listener(|this, _, _, cx| {
            this.leaving.update(cx, Leaving::reset);
            toast::show(Toast::success("External app link approvals reset"), cx);
        });
        let button = TextButton::new(names::APP_LINKS_RESET, "Reset", Look::Second)
            .disabled(is_empty)
            .draw(self.sizing, window, cx)
            .when(!is_empty, |button| button.on_click(Box::new(reset)));
        self.row(("External app links", hint), button, window, cx)
            .named(names::APP_LINKS_ROW)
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
            .chain(ASKS.then(|| self.app_links(window, cx).into_any_element()))
            .collect();
        let theme = cx.theme();
        section("General", rows(all, theme), theme, window)
    }
}
