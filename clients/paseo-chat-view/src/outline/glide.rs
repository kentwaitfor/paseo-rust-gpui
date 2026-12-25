//! What does not change at once: the marks of the ticks, and how far the list is.

use std::time::Duration;

use gpui::{Pixels, Rgba, px};
use paseo_ui::curve::{ease_in_out, ease_out};

const MARK: Duration = Duration::from_millis(140);

/// The line that shows a tick.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct Mark {
    pub(super) width: Pixels,
    pub(super) height: Pixels,
    pub(super) color: Rgba,
}

/// Something on its way from one state to another, on a steady clock.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct Glide<T> {
    from: T,
    pub(super) to: T,
    since: Duration,
    takes: Duration,
}

impl<T> Glide<T> {
    pub(super) fn is_moving(&self, now: Duration) -> bool {
        now.saturating_sub(self.since) < self.takes
    }

    fn part(&self, now: Duration) -> f32 {
        if !self.is_moving(now) {
            return 1.;
        }
        now.saturating_sub(self.since).as_secs_f32() / self.takes.as_secs_f32()
    }
}

impl Glide<Mark> {
    pub(super) const fn at(mark: Mark) -> Self {
        Self {
            from: mark,
            to: mark,
            since: Duration::ZERO,
            takes: Duration::ZERO,
        }
    }

    /// Turns to another state from wherever it is.
    pub(super) fn towards(&mut self, to: Mark, now: Duration) {
        if self.to != to {
            *self = Self {
                from: self.now(now),
                to,
                since: now,
                takes: MARK,
            };
        }
    }

    pub(super) fn now(&self, now: Duration) -> Mark {
        let part = ease_out(self.part(now));
        if part >= 1. {
            return self.to;
        }
        let between = |from: f32, to: f32| from + (to - from) * part;
        let (from, to) = (self.from, self.to);
        Mark {
            width: from.width + (to.width - from.width) * part,
            height: from.height + (to.height - from.height) * part,
            color: Rgba {
                r: between(from.color.r, to.color.r),
                g: between(from.color.g, to.color.g),
                b: between(from.color.b, to.color.b),
                a: between(from.color.a, to.color.a),
            },
        }
    }
}

impl Glide<Pixels> {
    /// A list that scrolls. The farther it goes the longer that takes, as in Chromium.
    pub(super) fn scroll(from: Pixels, to: Pixels, now: Duration) -> Self {
        let frames = f32::from((to - from).abs()).sqrt().min(43.2);
        Self {
            from,
            to,
            since: now,
            takes: Duration::from_secs_f32(frames / 60.),
        }
    }

    pub(super) fn now(&self, now: Duration) -> Pixels {
        self.from + px(f32::from(self.to - self.from) * ease_in_out(self.part(now)))
    }
}
