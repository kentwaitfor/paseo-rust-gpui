//! Looking for a text in a chat: the bar over it, and the way to each match.

use std::time::Duration;

use gpui::prelude::*;
use gpui::{
    App, Context, Entity, FontWeight, ListOffset, Pixels, Role, Subscription, Task, Window, div, px,
};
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
use crate::opened::Fold;
use crate::row::is_compact;
use crate::view::{ChatEvent, ChatView};

/// Between the top of the chat and what somebody goes to, or the bar.
const INSET: Pixels = px(8.);
/// Something that can't be shown by then can't be shown at all.
const PATIENCE: Duration = Duration::from_secs(5);
/// Closer than this, a match is where it should be.
const TOLERANCE: Pixels = px(1.);
/// It is there once it was so in this many frames.
const STABLE_FRAMES: u8 = 2;
/// Rows can still get other heights while it goes there, but not forever.
const MOST_FRAMES: u8 = 24;

pub(crate) struct Search {
    find: Find,
    bar: Option<(Entity<FindBar>, Subscription)>,
    /// The messages that the client was asked for, and how often it had got some before.
    jump: Option<(Run, u64)>,
    reveal: Option<Reveal>,
    /// The message that shows everything because of its match.
    selected: Option<String>,
    /// How much of the chat the bar takes.
    height: Pixels,
    _wake: Option<Task<()>>,
}

impl Search {
    pub(crate) fn new() -> Self {
        Self {
            find: Find::default(),
            bar: None,
            jump: None,
            reveal: None,
            selected: None,
            height: px(0.),
            _wake: None,
        }
    }

    pub(crate) fn has_selected(&self, id: &str) -> bool {
        self.selected.as_deref() == Some(id)
    }
}

/// The way to a match.
struct Reveal {
    run: Run,
    id: String,
    which: Which,
    /// On the steady clock.
    until: Duration,
    step: Step,
}

#[derive(Clone, Copy)]
enum Step {
    /// The message has to come into the list.
    Coming,
    /// It has to be drawn.
    Drawing,
    /// The list is moved until this match is below the bar.
    Settling { at: usize, frames: u8, stable: u8 },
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

    /// Closes the bar, such as when the chat is not to see any more.
    pub fn stop_finding(&mut self, cx: &mut Context<Self>) {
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
                    self.search.reveal = Some(Reveal {
                        run,
                        id,
                        which,
                        until: self.now(cx).steady + PATIENCE,
                        step: Step::Coming,
                    });
                }
                Wanted::Forget => {
                    self.search.jump = None;
                    self.search.reveal = None;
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

    /// Which item of the list a message is.
    fn at(&self, id: &str) -> Option<usize> {
        let at = self.rows().iter().position(|row| row.item.id() == id)?;
        Some(at + 1)
    }

    /// The user moves the chat, so nothing else does.
    pub(crate) fn stop_settling(&mut self) {
        let is_settling = |reveal: &mut Reveal| matches!(reveal.step, Step::Settling { .. });
        self.search.reveal.take_if(is_settling);
    }

    /// Goes on to a match. Runs after each drawing.
    pub(crate) fn follow_reveal(&mut self, cx: &mut Context<Self>) {
        let Some(mut reveal) = self.search.reveal.take() else {
            return;
        };
        // There has to be another drawing.
        cx.notify();
        let is_late = self.now(cx).steady >= reveal.until;
        reveal.step = match reveal.step {
            Step::Coming | Step::Drawing if is_late => {
                self.search.find.revealed(reveal.run, None);
                return self.follow_find(cx);
            }
            Step::Coming => self.bring(&reveal.id),
            Step::Drawing => match self.count(&reveal, cx) {
                Some(revealed) => {
                    self.search.find.revealed(reveal.run, Some(revealed));
                    self.follow_find(cx);
                    if revealed.count == 0 {
                        return;
                    }
                    Step::Settling {
                        at: revealed.at,
                        frames: 0,
                        stable: 0,
                    }
                }
                None => Step::Drawing,
            },
            Step::Settling { at, frames, stable } => {
                let Some(is_there) = self.settle(&reveal.id, at, cx) else {
                    return;
                };
                let (frames, stable) = (frames + 1, if is_there { stable + 1 } else { 0 });
                if stable >= STABLE_FRAMES || frames >= MOST_FRAMES {
                    return;
                }
                Step::Settling { at, frames, stable }
            }
        };
        self.search.reveal = Some(reveal);
    }

    /// Gets a message to the top of the view, once it is in the list.
    fn bring(&mut self, id: &str) -> Step {
        let Some(at) = self.at(id) else {
            if let Some(host) = self.shown.stand_in(id) {
                let fold = Fold::Turn(host.to_owned());
                if !self.opened.has(&fold) {
                    self.opened.toggle(fold);
                }
            } else {
                let settled = &self.shown.placed[..self.shown.settled];
                self.window.reveal(settled, id);
            }
            self.look_again();
            return Step::Coming;
        };
        self.list.pause_following_tail();
        self.list.scroll_to(ListOffset {
            item_ix: at,
            offset_in_item: px(0.),
        });
        self.list.scroll_by(-INSET);
        Step::Drawing
    }

    /// Marks a match, and tells how many the message has. `None` if it is not drawn yet.
    fn count(&self, reveal: &Reveal, cx: &mut Context<Self>) -> Option<Revealed> {
        self.list.bounds_for_item(self.at(&reveal.id)?)?;
        let matches = self.matches(&reveal.id, cx);
        let count = matches.len();
        let at = match reveal.which {
            Which::At(at) => at.min(count.saturating_sub(1)),
            Which::Last => count.saturating_sub(1),
        };
        let found = matches.into_iter().nth(at);
        self.texts.update(cx, |texts, cx| texts.mark(found, cx));
        Some(Revealed { at, count })
    }

    fn matches(&self, id: &str, cx: &App) -> Vec<Match> {
        let query = Query::new(self.search.find.query());
        query.map_or_else(Vec::new, |query| {
            self.texts.read(cx).matches(id, &query, cx)
        })
    }

    /// Moves the list so that a match is right below the bar. Tells whether it was there already, and `None` if the
    /// list can't be moved so far.
    fn settle(&self, id: &str, at: usize, cx: &mut Context<Self>) -> Option<bool> {
        let Some(found) = self.matches(id, cx).into_iter().nth(at) else {
            return Some(false);
        };
        let top = self.texts.read(cx).top_of(&found, cx);
        self.texts
            .update(cx, |texts, cx| texts.mark(Some(found), cx));
        let Some(top) = top else {
            return Some(false);
        };
        let wanted = self.list.viewport_bounds().top() + INSET + self.search.height + INSET;
        let by = top - wanted;
        if by.abs() <= TOLERANCE {
            return Some(true);
        }
        let (offset, most) = self.offset();
        if by > px(0.) && offset >= most - TOLERANCE {
            return None;
        }
        self.list.scroll_by(by);
        Some(false)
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
