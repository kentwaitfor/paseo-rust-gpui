//! Links that lead out of the app. A person is asked before one opens another program.
//!
//! In Paseo's desktop app the system asks. GPUI's question of the system has no place for "always",
//! so the sheet of Paseo's phone app is used everywhere. In a browser, the browser asks.

use std::collections::VecDeque;

use gpui::prelude::*;
use gpui::{
    AnyWindowHandle, App, Context, Empty, Entity, EventEmitter, Global, SharedString, Window, div,
    px,
};
use paseo_content::links::{Address, Allowed, Answer, Place, Questions, Request, Scheme, Step};

use crate::card::{Room, Texts, line, row, rows};
use crate::layout::Sizing;
use crate::names::{Name, Named};
use crate::sheet::{Done, Filling};
use crate::shell::Shell;
use crate::storage::storage;
use crate::switch::switch;
use crate::text_button::{Look, TextButton};
use crate::theme::ActiveTheme;

pub const QUESTION: Name = Name::new("external-protocol-prompt");
pub const URL: Name = Name::new("external-protocol-prompt-url");
pub const ALWAYS: Name = Name::new("external-protocol-prompt-always-allow");
pub const CANCEL: Name = Name::new("external-protocol-prompt-cancel");
pub const OPEN: Name = Name::new("external-protocol-prompt-open");

/// Paseo's name for it on a phone. On a desktop it has a file of the same shape.
const KEPT: &str = "@paseo:external-protocols";

/// Whether this app asks, and not the browser.
pub const ASKS: bool = !cfg!(target_family = "wasm");

/// Follows a link that was pressed in the window in front. The place it leads to in Paseo itself is for the caller to show. Nothing happens
/// if it is no address, or one that nobody may open from a text.
#[must_use = "a place in Paseo has to be shown"]
pub fn open(url: &str, cx: &mut App) -> Option<Place> {
    match Address::of(url) {
        Address::Web(url) => cx.open_url(&url),
        Address::Program { url, .. } if !ASKS => cx.open_url(&url),
        Address::Program { url, scheme } => {
            let scheme = Scheme::of(&format!("{scheme}:"))?;
            let front = cx.active_window();
            let from = front.or_else(|| cx.windows().first().copied())?;
            let request = Request { scheme, url, from };
            Leaving::of(cx).update(cx, |leaving, cx| {
                let step = leaving.questions.follow(request);
                leaving.go_on(step, cx);
            });
        }
        Address::Internal { place, .. } => return Some(place),
        Address::Blocked | Address::None => {}
    }
    None
}

/// The question about one link, and what waits for its answer.
pub struct Leaving {
    questions: Questions<AnyWindowHandle>,
}

struct Handle(Entity<Leaving>);

impl Global for Handle {}

impl Leaving {
    /// It is the same for all windows. Observe it to show what is allowed.
    pub fn of(cx: &mut App) -> Entity<Self> {
        if let Some(handle) = cx.try_global::<Handle>() {
            return handle.0.clone();
        }
        let kept = storage(cx).read(KEPT).filter(|text| !text.is_empty());
        // What can't be read allows nothing.
        let allowed = kept.and_then(|text| Allowed::read(&text).ok());
        let questions = Questions::new(allowed.unwrap_or_default());
        let leaving = cx.new(|_| Self { questions });
        cx.set_global(Handle(leaving.clone()));
        leaving
    }

    pub const fn allowed(&self) -> &Allowed {
        self.questions.allowed()
    }

    /// Asks about all programs again.
    pub fn reset(&mut self, cx: &mut Context<Self>) {
        self.questions.reset();
        self.keep(cx);
    }

    fn keep(&self, cx: &mut Context<Self>) {
        storage(cx).write(KEPT, &self.allowed().write());
        cx.notify();
    }

    fn go_on(
        &mut self,
        steps: impl IntoIterator<Item = Step<AnyWindowHandle>>,
        cx: &mut Context<Self>,
    ) {
        let mut steps: VecDeque<_> = steps.into_iter().collect();
        while let Some(step) = steps.pop_front() {
            match step {
                Step::Open(url) => cx.open_url(&url),
                Step::Keep => self.keep(cx),
                Step::Ask(request) => Self::ask(request, cx),
            }
        }
    }

    /// The window may be busy with the press that led here.
    fn ask(request: Request<AnyWindowHandle>, cx: &mut Context<Self>) {
        let this = cx.entity();
        cx.defer(move |cx| {
            let asked = request.from.update(cx, |_, window, cx| {
                let shell = window.root::<Shell>().flatten()?;
                let question = cx.new(|cx| Question::new(request, this.clone(), cx));
                shell.update(cx, |shell, cx| {
                    shell.open_sheet(QUESTION, question, window, cx);
                });
                Some(())
            });
            // The window is gone, so nobody can say yes.
            if !matches!(asked, Ok(Some(()))) {
                this.update(cx, |leaving, cx| leaving.answer(Answer::No, cx));
            }
        });
    }

    fn answer(&mut self, answer: Answer, cx: &mut Context<Self>) {
        let steps = self.questions.answer(answer);
        self.go_on(steps, cx);
    }
}

struct Question {
    scheme: SharedString,
    url: SharedString,
    is_always: bool,
    is_answered: bool,
    leaving: Entity<Leaving>,
}

impl EventEmitter<Done> for Question {}

impl Question {
    fn new(
        request: Request<AnyWindowHandle>,
        leaving: Entity<Leaving>,
        cx: &mut Context<Self>,
    ) -> Self {
        // Another sheet can take its place, or the window can go away.
        cx.on_release(|question, cx| question.answer(Answer::No, cx))
            .detach();
        Self {
            scheme: request.scheme.to_string().into(),
            url: request.url.into(),
            is_always: false,
            is_answered: false,
            leaving,
        }
    }

    fn answer(&mut self, answer: Answer, cx: &mut App) {
        if !std::mem::replace(&mut self.is_answered, true) {
            self.leaving
                .update(cx, |leaving, cx| leaving.answer(answer, cx));
        }
    }
}

impl Filling for Question {
    fn title(&self) -> SharedString {
        "Open external link".into()
    }

    fn has_footer(&self) -> bool {
        false
    }

    fn left(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        self.answer(Answer::No, cx);
    }

    fn body(
        &mut self,
        sizing: Sizing,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let always: SharedString = format!("Always allow {} links", self.scheme).into();
        let turn = Box::new(cx.listener(|question, _, _, cx| {
            question.is_always = !question.is_always;
            cx.notify();
        }));
        let is_on = self.is_always;
        let always_switch = switch(
            ALWAYS,
            always.clone(),
            is_on,
            Some(turn),
            sizing,
            window,
            cx,
        );
        let cancel = TextButton::new(CANCEL, "Cancel", Look::Second)
            .draw(sizing, window, cx)
            .on_click(Box::new(cx.listener(|_, _, _, cx| cx.emit(Done))));
        let open = TextButton::new(OPEN, "Open", Look::Main)
            .draw(sizing, window, cx)
            .on_click(Box::new(cx.listener(|question, _, _, cx| {
                let answer = match question.is_always {
                    true => Answer::Always,
                    false => Answer::Once,
                };
                question.answer(answer, cx);
                cx.emit(Done);
            })));
        let theme = cx.theme();
        let (base, small) = (theme.font_sizes.base, theme.font_sizes.sm);
        let text = format!(r#"Open "{}" link in another app?"#, self.scheme);
        let url = div()
            .named(URL)
            .mt_1()
            // It has the room of the control, which this row does without.
            .mr(px(-12.))
            .text_size(small)
            .line_height(line(small, window))
            .text_color(theme.colors.foreground_muted)
            .child(self.url.clone());
        let link = Texts {
            title: Some("Link".into()),
            note: Some(url.into_any_element()),
            ..Texts::default()
        };
        let nothing = (Empty.into_any_element(), Room::Own);
        let link = row(link, nothing, sizing, theme, window);
        let control = (always_switch.into_any_element(), Room::Own);
        let always = row((always, None), control, sizing, theme, window);
        div()
            .flex()
            .flex_col()
            .gap_4()
            .child(
                div()
                    .text_size(base)
                    .line_height(line(base, window))
                    .text_color(theme.colors.foreground_muted)
                    .child(text),
            )
            .child(rows([link, always], theme))
            .child(
                div()
                    .mt_4()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(cancel.flex_1())
                    .child(open.flex_1()),
            )
    }
}
