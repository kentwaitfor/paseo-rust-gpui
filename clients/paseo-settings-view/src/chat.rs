//! How chats and the panes beside them work.

use gpui::prelude::*;
use gpui::{Context, Div, Entity, Window, div};
use paseo_settings::Settings;
use paseo_ui::control::Press;
use paseo_ui::layout::Sizing;
use paseo_ui::switch::switch;
use paseo_ui::theme::ActiveTheme;

use crate::choices::Choices;
use crate::names;
use crate::select::{Question, Select, Source};
use crate::typed::{Typed, TypedField};
use paseo_ui::card::{Room, row, rows, section};

/// Paseo's phone app has none of what needs a keyboard or room beside the chat.
const IS_PHONE: bool = cfg!(target_os = "ios");
/// Paseo's web page opens everything in one place.
const HAS_PLACES: bool = !IS_PHONE && !cfg!(target_family = "wasm");

/// Something that is on or off.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Turn {
    Thoughts,
    Outline,
    VimKeys,
}

impl Turn {
    const fn texts(self) -> (&'static str, &'static str) {
        match self {
            Self::Thoughts => (
                "Always expand reasoning",
                "Show agent thinking and chain-of-thought blocks fully expanded by default",
            ),
            Self::Outline => (
                "Chat outline",
                "Show an outline for jumping between prompts",
            ),
            Self::VimKeys => (
                "Vim keybindings",
                "Applies to source files on web and desktop.",
            ),
        }
    }

    const fn of(self, settings: &mut Settings) -> &mut bool {
        match self {
            Self::Thoughts => &mut settings.expands_thoughts,
            Self::Outline => &mut settings.has_outline,
            Self::VimKeys => &mut settings.has_vim_keys,
        }
    }
}

pub(crate) struct Chat {
    choices: Entity<Choices>,
    sending: Vec<Entity<Select>>,
    display: Entity<Select>,
    places: Vec<Entity<Select>>,
    scrollback: Entity<TypedField>,
    sizing: Sizing,
}

impl Chat {
    pub(crate) fn new(
        choices: Entity<Choices>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        cx.observe(&choices, |_, _, cx| cx.notify()).detach();
        let mut select = |question| {
            let select = cx.new(|cx| Select::new(question, choices.clone(), cx));
            cx.observe(&select, |_, _, cx| cx.notify()).detach();
            select
        };
        let sending = match IS_PHONE {
            true => vec![Question::SendBehavior],
            false => vec![Question::SendShortcut, Question::SendBehavior],
        };
        let sources = [
            Source::ExplorerFiles,
            Source::Diffs,
            Source::ChatFiles,
            Source::DiffFiles,
            Source::Subagents,
        ];
        let others = [Question::PullRequests, Question::ServiceUrls];
        let places = sources.map(Question::Place).into_iter().chain(others);
        let places = places.filter(|_| HAS_PLACES);
        let sending = sending.into_iter().map(&mut select).collect();
        let display = select(Question::ChatDisplay);
        let places = places.map(&mut select).collect();
        let scrollback = cx.new(|cx| TypedField::new(Typed::Scrollback, &choices, window, cx));
        cx.observe(&scrollback, |_, _, cx| cx.notify()).detach();
        Self {
            choices,
            sending,
            display,
            places,
            scrollback,
            sizing: Sizing::Pointer,
        }
    }

    /// Call it before each time it is drawn.
    pub(crate) const fn fit(&mut self, sizing: Sizing) {
        self.sizing = sizing;
    }

    fn turn(&self, turn: Turn, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let (title, hint) = turn.texts();
        let mut settings = self.choices.read(cx).settings().clone();
        let is_on = *turn.of(&mut settings);
        let press: Press = Box::new(cx.listener(move |this, _, _, cx| {
            this.choices.update(cx, |choices, cx| {
                choices.change(|settings| *turn.of(settings) = !is_on, cx);
            });
        }));
        let name = match turn {
            Turn::Thoughts => names::THOUGHTS,
            Turn::Outline => names::OUTLINE,
            Turn::VimKeys => names::VIM_KEYS,
        };
        let switch = switch(name, title, is_on, Some(press), self.sizing, window, cx);
        let control = (switch.into_any_element(), Room::Own);
        row(
            (title.into(), Some(hint.into())),
            control,
            self.sizing,
            cx.theme(),
            window,
        )
    }
}

impl Render for Chat {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let sizing = self.sizing;
        let select = |select: &Entity<Select>, window: &mut Window, cx: &mut Context<Self>| {
            select.update(cx, |select, cx| select.row(sizing, window, cx))
        };
        let mut sending = vec![];
        for own in &self.sending {
            sending.push(select(own, window, cx));
        }
        let mut places = vec![];
        for own in &self.places {
            places.push(select(own, window, cx));
        }
        let mut detail = vec![
            self.turn(Turn::Thoughts, window, cx),
            select(&self.display, window, cx),
        ];
        let mut editor = vec![];
        if !IS_PHONE {
            detail.push(self.turn(Turn::Outline, window, cx));
            editor.push(self.turn(Turn::VimKeys, window, cx));
        }
        let scrollback = self
            .scrollback
            .update(cx, |field, cx| field.row(sizing, window, cx));
        let sections = [
            ("Sending", sending),
            ("Detail level", detail),
            ("Open location", places),
            ("Editor", editor),
            ("Terminal", vec![scrollback]),
        ];
        let theme = cx.theme();
        let sections = sections.into_iter().filter(|(_, own)| !own.is_empty());
        div().children(sections.map(|(title, own)| section(title, rows(own, theme), theme, window)))
    }
}
