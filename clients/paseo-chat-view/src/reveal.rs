//! The way to a row of the chat, such as one with a match: it is taken into the list, drawn, and moved to its place.

use std::time::Duration;

use gpui::{Context, ListOffset, Pixels, px};
use paseo_chat::find::{Run, Which};

use crate::opened::Fold;
use crate::view::ChatView;

/// Between the top of the chat and what somebody goes to, or the bar.
pub(crate) const INSET: Pixels = px(8.);
/// Something that can't be shown by then can't be shown at all.
const PATIENCE: Duration = Duration::from_secs(5);
/// Closer than this, it is where it should be.
const TOLERANCE: Pixels = px(1.);
/// It is there once it was so in this many frames.
const STABLE_FRAMES: u8 = 2;
/// Rows can still get other heights while it goes there, but not forever.
const MOST_FRAMES: u8 = 24;

pub(crate) struct Reveal {
    id: String,
    goal: Goal,
    /// On the steady clock.
    until: Duration,
    step: Step,
}

/// What of a row the user wants to see.
#[derive(Debug, Clone, Copy)]
pub(crate) enum Goal {
    /// Its top, below the top of the chat.
    Row,
    /// One of the matches in it, below the bar.
    Match { run: Run, which: Which },
}

#[derive(Clone, Copy)]
enum Step {
    /// The row has to come into the list.
    Coming,
    /// It has to be drawn.
    Drawing,
    /// The list is moved until it is in its place. A goal in the row has a number.
    Settling {
        at: Option<usize>,
        frames: u8,
        stable: u8,
    },
}

impl ChatView {
    /// Goes to a row that is loaded.
    pub(crate) fn reveal(&mut self, id: String, goal: Goal, cx: &mut Context<Self>) {
        self.reveal = Some(Reveal {
            id,
            goal,
            until: self.now(cx).steady + PATIENCE,
            step: Step::Coming,
        });
        cx.notify();
    }

    pub(crate) fn stop_reveal_of_match(&mut self) {
        self.reveal
            .take_if(|reveal| matches!(reveal.goal, Goal::Match { .. }));
    }

    /// The user moves the chat, so nothing else does.
    pub(crate) fn stop_settling(&mut self) {
        self.reveal
            .take_if(|reveal| matches!(reveal.step, Step::Settling { .. }));
    }

    /// Goes on. Runs after each drawing.
    pub(crate) fn follow_reveal(&mut self, cx: &mut Context<Self>) {
        let Some(mut reveal) = self.reveal.take() else {
            return;
        };
        // There has to be another drawing.
        cx.notify();
        let is_late = self.now(cx).steady >= reveal.until;
        reveal.step = match reveal.step {
            Step::Coming | Step::Drawing if is_late => {
                if let Goal::Match { run, .. } = reveal.goal {
                    self.revealed(run, None, cx);
                }
                return;
            }
            Step::Coming => self.bring(&reveal.id),
            Step::Drawing if !self.is_drawn(&reveal.id) => Step::Drawing,
            Step::Drawing => {
                let at = match reveal.goal {
                    Goal::Row => None,
                    Goal::Match { run, which } => {
                        let revealed = self.mark_match(&reveal.id, which, cx);
                        self.revealed(run, Some(revealed), cx);
                        if revealed.count == 0 {
                            return;
                        }
                        Some(revealed.at)
                    }
                };
                Step::Settling {
                    at,
                    frames: 0,
                    stable: 0,
                }
            }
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
        self.reveal = Some(reveal);
    }

    /// Which item of the list a row is.
    pub(crate) fn at(&self, id: &str) -> Option<usize> {
        let at = self.rows().iter().position(|row| row.item.id() == id)?;
        Some(at + 1)
    }

    fn is_drawn(&self, id: &str) -> bool {
        let at = self.at(id);
        at.is_some_and(|at| self.list.bounds_for_item(at).is_some())
    }

    /// Gets a row to the top of the view, once it is in the list.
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

    /// Moves the list so that a row, or a match in it, is in its place. Tells whether it was there already, and
    /// `None` if the list can't be moved so far.
    fn settle(&self, id: &str, at: Option<usize>, cx: &mut Context<Self>) -> Option<bool> {
        let (top, below) = match at {
            Some(at) => (self.top_of_match(id, at, cx), self.search.height + INSET),
            None => (self.top_of_row(id), px(0.)),
        };
        let Some(top) = top else {
            return Some(false);
        };
        let by = top - (self.list.viewport_bounds().top() + INSET + below);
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

    fn top_of_row(&self, id: &str) -> Option<Pixels> {
        Some(self.list.bounds_for_item(self.at(id)?)?.top())
    }
}
