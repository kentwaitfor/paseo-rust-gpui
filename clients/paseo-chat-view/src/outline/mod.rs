//! The outline beside a chat: what it needs to know, and where a press on it goes.

mod glide;
mod list;
mod place;
mod rail;
mod ticks;

use std::sync::Arc;

use gpui::prelude::*;
use gpui::{Context, Entity, Pixels, Subscription, px};
use paseo_chat::outline::Prompts;
use paseo_client::chat::{Content, Place, Row};
use paseo_client::chats::{Load, OpenChat};
use paseo_ui::toast::{self, Toast};

use crate::reveal::Goal;
use crate::view::{ChatEvent, ChatView};
use rail::Jump;
pub(crate) use rail::Rail;

/// The top of the view is so far below its edge. A row has to reach further down to be the one that is read.
const READING_LINE: Pixels = px(8.);

/// What the chat does for its outline.
pub(crate) struct Outline {
    pub(crate) rail: Entity<Rail>,
    /// The chat has something new, and nobody looked yet whether it is a prompt.
    pub(crate) is_stale: bool,
    asked: Option<Asked>,
    /// Counts the questions. Only the answer to the last one is of use.
    questions: u64,
    /// The prompt that the client was asked for, and how often it had got some before.
    jump: Option<(i64, u64)>,
    _heard: Subscription,
}

/// The newest of the prompts that there were.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Asked {
    epoch: Arc<str>,
    last: Option<i64>,
}

impl Outline {
    pub(crate) fn new(cx: &mut Context<ChatView>) -> Self {
        let rail = cx.new(|cx| Rail::new(cx));
        let heard = cx.subscribe(&rail, |view, _, Jump(seq), cx| view.jump_to(*seq, cx));
        Self {
            rail,
            is_stale: true,
            asked: None,
            questions: 0,
            jump: None,
            _heard: heard,
        }
    }
}

fn rows(open: &OpenChat) -> impl Iterator<Item = &Arc<Row>> {
    let rows = &open.chat.rows;
    rows.settled.iter().chain(&rows.live)
}

/// The newest prompt that the chat has.
fn last_prompt(open: &OpenChat, epoch: &str) -> Option<i64> {
    let prompts = rows(open).filter(|row| matches!(row.content, Content::Prompt(_)));
    let places = prompts.filter_map(|row| row.position.as_ref());
    let own = places.filter(|at| *at.epoch == *epoch);
    own.map(|at| at.seq).max()
}

impl ChatView {
    /// The daemon has answered a [`ChatEvent::ListPrompts`]. `None` if it could not.
    pub fn listed(&mut self, question: u64, prompts: Option<Prompts>, cx: &mut Context<Self>) {
        let asked = self.outline.asked.as_ref();
        let is_last = question == self.outline.questions;
        let prompts = prompts.filter(|own| asked.is_some_and(|asked| asked.epoch == own.epoch));
        if let Some(prompts) = prompts.filter(|_| is_last) {
            let show = |rail: &mut Rail, cx: &mut Context<Rail>| rail.show(prompts.prompts, cx);
            self.outline.rail.update(cx, show);
        }
    }

    /// Asks for the prompts if there can be others now.
    fn follow_prompts(&mut self, cx: &mut Context<Self>) {
        if !std::mem::take(&mut self.outline.is_stale) {
            return;
        }
        let open = self.feed.open.clone();
        let epoch = open.chat.coverage.as_ref().map(|own| own.epoch.clone());
        let Some(epoch) = epoch.filter(|_| self.feed.has_outline) else {
            self.forget_prompts(cx);
            return;
        };
        if !open.is_synced {
            // Then it asks again.
            self.outline.asked = None;
            return;
        }
        let asked = Asked {
            last: last_prompt(&open, &epoch),
            epoch,
        };
        let before = self.outline.asked.as_ref();
        if before == Some(&asked) {
            return;
        }
        if before.is_some_and(|before| before.epoch != asked.epoch) {
            self.forget_prompts(cx);
        }
        self.outline.asked = Some(asked);
        self.outline.questions += 1;
        cx.emit(ChatEvent::ListPrompts(self.outline.questions));
    }

    fn forget_prompts(&mut self, cx: &mut Context<Self>) {
        self.outline.asked = None;
        self.outline.jump = None;
        let show = |rail: &mut Rail, cx: &mut Context<Rail>| rail.show(Arc::default(), cx);
        self.outline.rail.update(cx, show);
    }

    /// Runs after each drawing, when the places of the rows are known.
    pub(crate) fn follow_outline(&mut self, cx: &mut Context<Self>) {
        self.follow_prompts(cx);
        let reading = self.reading();
        self.outline
            .rail
            .update(cx, |rail, cx| rail.read(reading, cx));
    }

    /// The number of the row at the top of the view.
    fn reading(&self) -> Option<i64> {
        let rows = self.rows();
        let line = self.list.viewport_bounds().top() + READING_LINE;
        let first = self.list.logical_scroll_top().item_ix.saturating_sub(1);
        let is_read = |at: &usize| {
            let bounds = self.list.bounds_for_item(at + 1);
            bounds.is_some_and(|bounds| bounds.bottom() > line)
        };
        let read = (first..rows.len()).find(is_read);
        let row = read.map_or(rows.last(), |at| rows.get(at));
        Some(row?.item.position()?.seq)
    }

    fn jump_to(&mut self, seq: i64, cx: &mut Context<Self>) {
        self.outline.jump = None;
        if self.reveal_prompt(seq, cx) {
            return;
        }
        let Some(asked) = &self.outline.asked else {
            return;
        };
        let place = Place {
            epoch: asked.epoch.clone(),
            seq,
        };
        self.outline.jump = Some((seq, self.feed.open.ended_jumps));
        cx.emit(ChatEvent::Jump(place));
    }

    /// Goes to a prompt if it is loaded.
    fn reveal_prompt(&mut self, seq: i64, cx: &mut Context<Self>) -> bool {
        let has_number = |row: &&Arc<Row>| row.position.as_ref().is_some_and(|at| at.seq == seq);
        let id = rows(&self.feed.open).find(has_number);
        let id = id.map(|row| row.id.to_string());
        let is_there = id.is_some();
        if let Some(id) = id {
            self.reveal(id, Goal::Row, cx);
        }
        is_there
    }

    /// The chat has something new, which can be the prompt that was missing.
    pub(crate) fn go_on_with_jump(&mut self, cx: &mut Context<Self>) {
        let Some((seq, before)) = self.outline.jump else {
            return;
        };
        let has_ended = self.feed.open.ended_jumps > before;
        if self.reveal_prompt(seq, cx) || has_ended {
            self.outline.jump = None;
        }
        if has_ended && matches!(self.feed.open.jump, Load::Failed(_)) {
            toast::show(Toast::error("Couldn't load agent history"), cx);
        }
    }
}
