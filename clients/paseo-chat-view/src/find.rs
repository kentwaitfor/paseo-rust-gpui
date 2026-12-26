//! Looking for a text in a chat: the bar over it, and what it marks.

use gpui::prelude::*;
use gpui::{App, Context, Entity, FontWeight, Pixels, Role, Subscription, Task, Window, div, px};
use paseo_chat::find::{Failure, Find, Page, Phase, Revealed, Run, Task as Wanted, Which};
use paseo_client::chats::Load;
use paseo_content::markdown::find::Query;
use paseo_ui::content::Match;
use paseo_ui::control::{Control, Ring};
use paseo_ui::find_bar::{FindBar, FindEvent, Found};
use paseo_ui::font;
use paseo_ui::names::Named;
use paseo_ui::theme::{ActiveTheme, radius};

use crate::names;
use crate::outline::Rail;
use crate::reveal::{Goal, INSET};
use crate::row::is_compact;
use crate::view::{ChatEvent, ChatView};

pub(crate) struct Search {
    find: Find,
    bar: Option<(Entity<FindBar>, Subscription)>,
    /// The messages that the client was asked for, and how often it had got some before.
    jump: Option<(Run, u64)>,
    /// The message that shows everything because of its match.
    selected: Option<String>,
    /// How much of the chat the bar takes.
    pub(crate) height: Pixels,
    _wake: Option<Task<()>>,
}

impl Search {
    pub(crate) fn new() -> Self {
        Self {
            find: Find::default(),
            bar: None,
            jump: None,
            selected: None,
            height: px(0.),
            _wake: None,
        }
    }

    pub(crate) fn has_selected(&self, id: &str) -> bool {
        self.selected.as_deref() == Some(id)
    }
}

impl ChatView {
    /// Opens the bar that looks for a text, or goes to it.
    pub fn find(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (bar, _) = self.search.bar.get_or_insert_with(|| {
            let bar = cx.new(|cx| FindBar::new(names::FIND, window, cx));
            let heard = cx.subscribe_in(&bar, window, Self::hear_find_bar);
            (bar, heard)
        });
        let bar = bar.clone();
        let (history, now) = (self.feed.open.clone(), self.now(cx));
        self.search.find.open(history, now);
        self.follow_find(cx);
        bar.update(cx, |bar, cx| bar.focus(window, cx));
    }

    /// The chat is not to see any more, so the bar and what belongs to the mouse go.
    pub fn hide(&mut self, cx: &mut Context<Self>) {
        self.outline.rail.update(cx, Rail::leave);
        if self.search.find.is_open() {
            self.search.find.close();
            self.follow_find(cx);
        }
    }

    /// The daemon has answered a [`ChatEvent::Search`]. `None` if it could not.
    pub fn found(&mut self, run: Run, page: Option<Page>, cx: &mut Context<Self>) {
        self.search.find.answered(run, page);
        self.follow_find(cx);
    }

    fn hear_find_bar(
        &mut self,
        bar: &Entity<FindBar>,
        event: &FindEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let now = self.now(cx);
        let find = &mut self.search.find;
        match event {
            FindEvent::Changed => find.set_query(bar.read(cx).text(cx), now),
            FindEvent::Next => find.next(),
            FindEvent::Previous => find.previous(),
            FindEvent::Close => {
                find.close();
                window.focus(&self.focus, cx);
            }
            // Nothing in a chat can be replaced.
            FindEvent::ReplacementChanged | FindEvent::Replace | FindEvent::ReplaceAll => {}
        }
        self.follow_find(cx);
    }

    /// The chat has something new.
    pub(crate) fn find_in_new(&mut self, cx: &mut Context<Self>) {
        if !self.search.find.is_open() {
            return;
        }
        let open = self.feed.open.clone();
        self.search.find.show(open.clone());
        let jump = self.search.jump;
        if let Some((run, _)) = jump.filter(|(_, before)| open.ended_jumps > *before) {
            self.search.jump = None;
            let is_ok = !matches!(open.jump, Load::Failed(_));
            self.search.find.loaded(run, is_ok, self.now(cx));
        }
        self.follow_find(cx);
    }

    /// Does what the search wants, and shows how far it is.
    fn follow_find(&mut self, cx: &mut Context<Self>) {
        while let Some(wanted) = self.search.find.next_task() {
            match wanted {
                Wanted::Search { run, query, cursor } => {
                    cx.emit(ChatEvent::Search { run, query, cursor });
                }
                Wanted::Load { run, place } => {
                    self.search.jump = Some((run, self.feed.open.ended_jumps));
                    cx.emit(ChatEvent::Jump(place));
                }
                Wanted::Reveal { run, id, which } => {
                    self.reveal(id, Goal::Match { run, which }, cx);
                }
                Wanted::Forget => {
                    self.search.jump = None;
                    self.stop_reveal_of_match();
                    self.texts.update(cx, |texts, cx| texts.mark(None, cx));
                }
            }
        }
        self.show_selected();
        let found = found(self.search.find.phase());
        if let Some((bar, _)) = &self.search.bar {
            bar.update(cx, |bar, cx| bar.show(found, cx));
        }
        self.search._wake = self.search.find.wake_at().map(|at| {
            let rest = at.saturating_sub(self.now(cx).steady);
            let wait = cx.background_executor().timer(rest);
            cx.spawn(async move |view, cx| {
                wait.await;
                let _ = view.update(cx, |view, cx| {
                    let now = view.now(cx);
                    view.search.find.tick(now);
                    view.follow_find(cx);
                });
            })
        });
        cx.notify();
    }

    /// Marks a match, and tells how many the message has.
    pub(crate) fn mark_match(&self, id: &str, which: Which, cx: &mut Context<Self>) -> Revealed {
        let matches = self.matches(id, cx);
        let count = matches.len();
        let at = match which {
            Which::At(at) => at.min(count.saturating_sub(1)),
            Which::Last => count.saturating_sub(1),
        };
        let found = matches.into_iter().nth(at);
        self.texts.update(cx, |texts, cx| texts.mark(found, cx));
        Revealed { at, count }
    }

    /// Somebody got to a match, or could not.
    pub(crate) fn revealed(
        &mut self,
        run: Run,
        revealed: Option<Revealed>,
        cx: &mut Context<Self>,
    ) {
        self.search.find.revealed(run, revealed);
        self.follow_find(cx);
    }

    fn matches(&self, id: &str, cx: &App) -> Vec<Match> {
        let query = Query::new(self.search.find.query());
        query.map_or_else(Vec::new, |query| {
            self.texts.read(cx).matches(id, &query, cx)
        })
    }

    /// Marks a match again, which can have moved, and tells where it is on the screen.
    pub(crate) fn top_of_match(
        &self,
        id: &str,
        at: usize,
        cx: &mut Context<Self>,
    ) -> Option<Pixels> {
        let found = self.matches(id, cx).into_iter().nth(at)?;
        let top = self.texts.read(cx).top_of(&found, cx);
        self.texts
            .update(cx, |texts, cx| texts.mark(Some(found), cx));
        top
    }

    /// A very long message shows everything as long as one of its matches is to see.
    fn show_selected(&mut self) {
        let selected = self.search.find.selected();
        if self.search.selected.as_deref() == selected {
            return;
        }
        let new = selected.map(ToOwned::to_owned);
        let old = std::mem::replace(&mut self.search.selected, new);
        for id in [&old, &self.search.selected].into_iter().flatten() {
            if let Some(at) = self.at(id) {
                self.list.remeasure_items(at..at + 1);
            }
        }
    }

    /// The bar, over the end of the first line of the chat.
    pub(crate) fn draw_find_bar(
        &self,
        window: &Window,
        cx: &Context<Self>,
    ) -> Option<impl IntoElement + use<>> {
        let (bar, _) = self.search.bar.as_ref()?;
        if !self.search.find.is_open() {
            return None;
        }
        let failure = match self.search.find.phase() {
            Phase::Failed(failure) => Some(failure),
            _ => None,
        };
        let failure = failure.map(|failure| draw_failure(failure, window, cx));
        let view = cx.weak_entity();
        let over = div()
            .max_w_full()
            .flex()
            .flex_col()
            .items_start()
            .child(bar.clone())
            .children(failure);
        let place = div()
            .absolute()
            .top(INSET)
            .left_0()
            .right_3()
            .flex()
            .justify_end()
            .on_children_prepainted(move |bounds, _, cx| {
                let height = bounds.first().map_or(px(0.), |bounds| bounds.size.height);
                // The chat itself is drawn already. The next frame uses it.
                let _ = view.update(cx, |view, _| view.search.height = height);
            })
            .child(over);
        Some(place)
    }
}

fn found(phase: Phase) -> Found {
    match phase {
        Phase::Idle => Found::Unsaid,
        Phase::Searching => Found::Searching,
        Phase::Loading => Found::Loading,
        Phase::Failed(_) => Found::Failed,
        Phase::Ready { at, count } => Found::Matches {
            chosen: Some(at),
            total: count,
            has_more: false,
        },
    }
}

fn draw_failure(
    failure: Failure,
    window: &Window,
    cx: &Context<ChatView>,
) -> impl IntoElement + use<> {
    let theme = cx.theme();
    let size = theme.font_sizes.sm;
    let why = match failure {
        Failure::Connection => "Could not search this chat. Check the host connection and retry.",
        Failure::HistoryChanged => "The chat changed while searching. Search again.",
        Failure::Reveal => "Could not show this match. Retry.",
    };
    let bright = theme.colors.foreground;
    let retry = div()
        .named(names::FIND_RETRY)
        .role(Role::Button)
        .aria_label("Retry")
        .h(if is_compact(window) { px(32.) } else { px(28.) })
        .px(px(13.))
        .flex_none()
        .flex()
        .items_center()
        .rounded(radius::FULL)
        .font_weight(FontWeight::MEDIUM)
        .text_color(theme.colors.foreground_muted)
        .hover(move |button| button.text_color(bright))
        .active(|button| button.opacity(0.85))
        .child("Retry");
    let retry = Control::new(names::FIND_RETRY, retry, Ring::Around(radius::FULL)).on_click(
        Box::new(cx.listener(|view, _, _, cx| {
            let now = view.now(cx);
            view.search.find.retry(now);
            view.follow_find(cx);
        })),
    );
    div()
        .occlude()
        .w_full()
        .flex()
        .items_center()
        .p_2()
        .bg(theme.colors.surface1)
        .text_size(size)
        .line_height(font::line_height(size, window))
        .text_color(theme.colors.foreground)
        .child(div().flex_1().min_w_0().child(why))
        .child(retry)
        .named(names::FIND_FAILURE)
}
