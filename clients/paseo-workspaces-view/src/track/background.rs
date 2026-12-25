//! The list of what an agent runs in the background, which opens from its button.

use std::rc::Rc;

use gpui::prelude::*;
use gpui::{AnyElement, App, Context, Div, SharedString, WeakEntity, Window, div};
use paseo_client::background_work::{Progress, Row, StopToken, Stopping, Wish};
use paseo_ui::button::ghost_button;
use paseo_ui::control::Control;
use paseo_ui::elapsed::Elapsed;
use paseo_ui::font::lines;
use paseo_ui::menu::{self, Entry};
use paseo_ui::names::Name;
use paseo_ui::theme::{ActiveTheme, Theme};
use paseo_workspaces::State;

use super::rows::say;
use super::{Clock, TrackEvent, TrackView};
use crate::names;
use crate::sizes::Sizes;

pub(super) const TITLE: &str = "Background work";

/// What an agent runs in the background.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Background {
    /// How the agent is, if it works or waits.
    pub state: Option<State>,
    /// At least one. It can be known before the rows are.
    pub count: usize,
    pub progress: Progress,
    pub rows: Vec<Row>,
}

impl Background {
    pub(super) fn summary(&self) -> String {
        match self.count {
            1 => "1 background task".into(),
            count => format!("{count} background tasks"),
        }
    }
}

pub(super) fn entries(
    background: &Background,
    clock: &Clock,
    cx: &Context<TrackView>,
) -> Vec<Entry<TrackEvent>> {
    let mut entries = match background.progress {
        Progress::Ready => vec![],
        Progress::Waiting => vec![note("Waiting for background work details")],
        Progress::Failed => vec![note("Could not load background work"), retry()],
    };
    let is_ready = background.progress == Progress::Ready;
    let rows = background.rows.iter().map(|row| {
        let line = Line {
            row: row.clone(),
            is_ready,
            clock: clock.clone(),
            view: cx.weak_entity(),
        };
        let (name, label) = (line.name(names::BACKGROUND_ITEM), line.title());
        let draw: menu::Draw = Rc::new(move |_, window, cx| line.draw(window, cx));
        Entry::Row(menu::Row::to_read(name, label, draw))
    });
    entries.extend(rows);
    entries
}

fn note(text: &'static str) -> Entry<TrackEvent> {
    let draw: menu::Draw = Rc::new(move |_, window, cx| {
        vec![facts(window, cx.theme()).child(text).into_any_element()]
    });
    Entry::Row(menu::Row::to_read(names::BACKGROUND_NOTE, text, draw))
}

fn retry() -> Entry<TrackEvent> {
    let label = "Retry";
    let draw: menu::Draw = Rc::new(move |_, window, cx| {
        vec![title(window, cx.theme()).child(label).into_any_element()]
    });
    let action = TrackEvent::Background(Wish::Retry);
    let row = menu::Row::new(names::RETRY_BACKGROUND, label, action, draw);
    Entry::Row(row.stays_open(true))
}

/// A long text goes on below, here and in [`facts`].
fn title(window: &Window, theme: &Theme) -> Div {
    div()
        .min_w_0()
        .text_size(theme.font_sizes.base)
        .line_height(lines(window).0)
        .text_color(theme.colors.foreground)
}

fn facts(window: &Window, theme: &Theme) -> Div {
    div()
        .min_w_0()
        .text_size(theme.font_sizes.sm)
        .line_height(lines(window).1)
        .text_color(theme.colors.foreground_muted)
}

struct Line {
    row: Row,
    /// Whether the daemon told all of the list.
    is_ready: bool,
    clock: Clock,
    view: WeakEntity<TrackView>,
}

impl Line {
    fn title(&self) -> SharedString {
        self.row.item.title().to_owned().into()
    }

    fn name(&self, kind: &str) -> Name {
        let item = &self.row.item;
        let token = item.token.as_ref().map(|token| &token.0);
        Name::of(kind, token.unwrap_or(&item.id))
    }

    fn draw(&self, window: &Window, cx: &App) -> Vec<AnyElement> {
        let theme = cx.theme();
        let facts = || facts(window, theme);
        let command = self.row.item.command().map(ToOwned::to_owned);
        let has_failed = self.row.stopping == Some(Stopping::Failed);
        let text = div()
            .flex_grow(1.)
            .flex_shrink(1.)
            .min_w_0()
            .child(title(window, theme).child(self.title()))
            .children(command.map(|command| facts().child(command)))
            .child(facts().child(self.how_it_is()))
            .children(has_failed.then(|| facts().child("Could not confirm stop.")));
        let button = self.button(window, cx).map(IntoElement::into_any_element);
        [text.into_any_element()]
            .into_iter()
            .chain(button)
            .collect()
    }

    fn how_it_is(&self) -> AnyElement {
        let kind = self.row.item.kind.label();
        if !self.row.is_live {
            let how = match self.row.stopping {
                Some(Stopping::Asked) => "Stopping…",
                _ => "No longer running",
            };
            return format!("{kind} · {how}").into_any_element();
        }
        let (since, clock) = (self.row.item.since.unwrap_or_default(), self.clock.clone());
        Elapsed::new(move |cx| since.until(clock(cx).timestamp().as_millisecond()))
            .after(format!("{kind} · "))
            .into_any_element()
    }

    fn button(&self, window: &Window, cx: &App) -> Option<Control> {
        let (item, stopping) = (&self.row.item, self.row.stopping);
        let token = item.token.clone()?;
        if self.row.is_live {
            let is_asked = stopping == Some(Stopping::Asked);
            let label = if is_asked { "Stopping…" } else { "Stop" };
            let button = self.small(names::STOP_BACKGROUND, label, window, cx);
            let button = button.says(format!("Stop {}", item.title()));
            return (item.can_stop && self.is_ready)
                .then(|| self.on_press(button.disabled(is_asked), Wish::Stop, token));
        }
        (stopping == Some(Stopping::Failed)).then(|| {
            let button = self.small(names::DISMISS_BACKGROUND, "Dismiss", window, cx);
            self.on_press(button, Wish::Dismiss, token)
        })
    }

    fn small(&self, kind: &str, label: &'static str, window: &Window, cx: &App) -> Control {
        let sizing = Sizes::new(window, cx).sizing;
        ghost_button((self.name(kind), label), sizing, window, cx.theme())
    }

    fn on_press(&self, button: Control, wish: fn(StopToken) -> Wish, token: StopToken) -> Control {
        let view = self.view.clone();
        button.on_click(Box::new(move |_, _, cx| {
            say(&view, TrackEvent::Background(wish(token.clone())), cx);
        }))
    }
}
