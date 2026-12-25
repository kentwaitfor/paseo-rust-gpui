//! The outline beside a chat: a tick for each prompt, or for several of them in a long chat, whose prompts are in a
//! list then.
//!
//! The daemon tells all prompts, also those that are not loaded.

use std::f32::consts::PI;
use std::ops::Range;
use std::sync::Arc;
use std::time::Duration;

use paseo_protocol::AgentTimelineListPromptsResponseMessagePayload;

/// With more prompts than this, a tick stands for several.
pub const MOST_TICKS: usize = 24;
/// So many ticks from the mouse, they have their own size again.
pub const REACH: f32 = 3.;
/// Of a line in the list.
pub const LINE: f32 = 28.;
/// Above the first line of the list and below the last.
pub const PADDING: f32 = 4.;
/// How many lines of the list there are to see.
const LINES: usize = 11;
/// So many more are drawn on each side.
const SPARE: usize = 6;
/// Of the list, if there is room for all of it.
pub const HEIGHT: f32 = LINES as f32 * LINE + PADDING * 2.;

/// Before the first tick gets the mouse's attention, in case the mouse only crosses the outline.
const REST: Duration = Duration::from_millis(150);
/// A mouse that goes so far to the side is on its way across.
const CROSSING: f32 = 4.;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Prompt {
    pub seq: i64,
    /// How it starts.
    pub preview: Arc<str>,
}

/// All prompts of a chat, from the oldest to the newest.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Prompts {
    pub epoch: Arc<str>,
    pub prompts: Arc<[Prompt]>,
}

impl From<AgentTimelineListPromptsResponseMessagePayload> for Prompts {
    fn from(all: AgentTimelineListPromptsResponseMessagePayload) -> Self {
        let prompts = all.prompts.into_iter().map(|own| Prompt {
            seq: own.seq,
            preview: own.preview.into(),
        });
        Self {
            epoch: all.epoch.into(),
            prompts: prompts.collect(),
        }
    }
}

/// How the outline shows so many prompts.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Ticks {
    prompts: usize,
}

impl Ticks {
    #[must_use]
    pub const fn of(prompts: usize) -> Self {
        Self { prompts }
    }

    /// Whether a tick stands for several prompts, which are in a list.
    #[must_use]
    pub const fn has_list(self) -> bool {
        self.prompts > MOST_TICKS
    }

    #[must_use]
    pub const fn count(self) -> usize {
        if self.has_list() {
            MOST_TICKS
        } else {
            self.prompts
        }
    }

    /// Which prompts a tick stands for.
    #[must_use]
    pub fn prompts(self, tick: usize) -> Range<usize> {
        let count = self.count();
        if count == 0 {
            return 0..0;
        }
        let tick = tick.min(count - 1);
        tick * self.prompts / count..(tick + 1) * self.prompts / count
    }

    /// Which tick stands for a prompt.
    #[must_use]
    pub fn of_prompt(self, prompt: usize) -> Option<usize> {
        let is_there = prompt < self.prompts;
        is_there.then(|| ((prompt + 1) * self.count() - 1) / self.prompts)
    }

    /// Where a press on a tick goes: to the very ends from the first and the last, and to the middle from the others.
    #[must_use]
    pub fn goal(self, tick: usize) -> Option<usize> {
        let last = self.count().checked_sub(1)?;
        if tick == 0 {
            return Some(0);
        }
        if tick >= last {
            return Some(self.prompts - 1);
        }
        let own = self.prompts(tick);
        Some((own.start + own.end - 1) / 2)
    }

    /// Where the list has to be so that the prompts of a tick are in its middle. `height` is what there is to see of it.
    #[must_use]
    pub fn list_at(self, tick: usize, height: f32) -> f32 {
        let own = self.prompts(tick);
        self.place(exact(own.start + own.end - 1) / 2., height)
    }

    /// The same for one prompt.
    #[must_use]
    pub fn list_at_prompt(self, prompt: usize, height: f32) -> f32 {
        self.place(exact(prompt), height)
    }

    fn place(self, line: f32, height: f32) -> f32 {
        let most = (self.lines_height() + PADDING * 2. - height).max(0.);
        let wanted = if height >= HEIGHT {
            round(line - exact(LINES - 1) / 2.) * LINE
        } else {
            round(PADDING + (line + 0.5) * LINE - height / 2.)
        };
        wanted.clamp(0., most)
    }

    /// Of all lines of the list.
    #[must_use]
    pub fn lines_height(self) -> f32 {
        exact(self.prompts) * LINE
    }

    /// Which lines are drawn, when the list is `at` so many points.
    #[must_use]
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "neither is below zero, and a list is not that long"
    )]
    pub fn drawn_lines(self, at: f32, height: f32) -> Range<usize> {
        let first = ((at - PADDING).max(0.) / LINE).floor() as usize;
        let seen = (height / LINE).ceil().max(0.) as usize + 1;
        let end = (first + seen + SPARE).min(self.prompts);
        first.saturating_sub(SPARE).min(end)..end
    }
}

/// Which prompt the reader is below, if `seq` is at the top of the view.
#[must_use]
pub fn current(prompts: &[Prompt], seq: Option<i64>) -> Option<usize> {
    let seq = seq?;
    prompts
        .partition_point(|prompt| prompt.seq <= seq)
        .checked_sub(1)
}

/// How much a tick grows that is so many ticks from the one with the attention: from 1 to nothing.
#[must_use]
pub fn growth(distance: usize) -> f32 {
    let distance = exact(distance);
    if distance >= REACH {
        return 0.;
    }
    f32::midpoint(1., (PI * distance / REACH).cos())
}

#[expect(clippy::cast_precision_loss, reason = "no chat has so many prompts")]
fn exact(count: usize) -> f32 {
    count as f32
}

/// As a browser does it: halves go up.
fn round(number: f32) -> f32 {
    (number + 0.5).floor()
}

/// Where the mouse is.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Point {
    pub x: f32,
    pub y: f32,
}

/// Tells a mouse that wants something from the outline from one that only crosses it. All times are on the steady clock.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Intent {
    tick: Option<usize>,
    /// Movements count from here.
    from: Option<Point>,
    /// It wants something.
    is_active: bool,
    due: Option<Duration>,
}

impl Intent {
    /// The mouse comes onto the outline.
    pub const fn enter(&mut self, at: Point) {
        self.from = Some(at);
    }

    /// The mouse comes onto a tick. Tells whether that one gets the attention.
    pub fn point_at(&mut self, tick: usize, now: Duration) -> bool {
        self.tick = Some(tick);
        if !self.is_active && self.due.is_none() {
            self.due = Some(now + REST);
        }
        self.is_active
    }

    /// The mouse moves over the outline.
    pub fn move_to(&mut self, at: Point, now: Duration) {
        let Some(from) = self.from.filter(|_| !self.is_active) else {
            return;
        };
        let (aside, along) = ((at.x - from.x).abs(), (at.y - from.y).abs());
        if along < aside && aside < CROSSING {
            return;
        }
        self.from = Some(at);
        if along < aside && self.tick.is_some() {
            self.due = Some(now + REST);
        }
    }

    /// The mouse is gone.
    pub fn leave(&mut self) {
        *self = Self::default();
    }

    /// When to call [`Self::wake`].
    #[must_use]
    pub const fn wake_at(&self) -> Option<Duration> {
        self.due
    }

    /// The tick that gets the attention now.
    pub fn wake(&mut self, now: Duration) -> Option<usize> {
        self.due.take_if(|due| *due <= now)?;
        self.is_active = true;
        self.tick
    }
}
