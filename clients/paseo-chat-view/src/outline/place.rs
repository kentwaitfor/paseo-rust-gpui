//! Where the outline is in the chat.

use std::ops::Range;

use gpui::{Bounds, Pixels, Point, point, px, size};
use paseo_chat::outline::{HEIGHT, LINE, PADDING, Ticks};

const LEFT: Pixels = px(8.);
pub(super) const WIDTH: Pixels = px(36.);
const TICK: Pixels = px(8.);
/// Between the ticks and what belongs to them.
pub(super) const GAP: Pixels = px(4.);
const LIST_WIDTH: Pixels = px(320.);
/// Between the list and the edge of the chat.
const AROUND: Pixels = px(8.);

/// All places are those in the chat, not on the screen.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct Room {
    /// Of the chat.
    height: Pixels,
    ticks: Ticks,
}

impl Room {
    pub(super) const fn new(height: Pixels, ticks: Ticks) -> Self {
        Self { height, ticks }
    }

    /// What belongs to the ticks, also above and below them.
    pub(super) fn rail(self) -> Bounds<Pixels> {
        let height = if self.ticks.has_list() {
            TICK * self.ticks.count()
        } else {
            self.height * 0.8
        };
        let top = (self.height - height) / 2.;
        Bounds::new(point(LEFT, top), size(WIDTH, height))
    }

    /// They get closer if there are too many.
    pub(super) fn tick(self) -> Pixels {
        #[expect(clippy::cast_precision_loss, reason = "there are only a few")]
        let count = self.ticks.count().max(1) as f32;
        (self.rail().size.height / count).min(TICK)
    }

    pub(super) fn first_tick(self) -> Pixels {
        let rail = self.rail();
        rail.top() + (rail.size.height - self.tick() * self.ticks.count()) / 2.
    }

    pub(super) fn tick_at(self, at: Point<Pixels>) -> Option<usize> {
        let below = at.y - self.first_tick();
        if !self.rail().contains(&at) || below < px(0.) {
            return None;
        }
        #[expect(
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            reason = "it is not below zero, and there are only a few"
        )]
        let tick = (below / self.tick()) as usize;
        Some(tick).filter(|tick| *tick < self.ticks.count())
    }

    pub(super) fn list(self) -> Bounds<Pixels> {
        let least = px(LINE + PADDING * 2.);
        let height = px(HEIGHT).min((self.height - AROUND * 2.).max(least));
        let top = ((self.height - height) / 2.).round();
        let left = self.rail().right() + GAP;
        Bounds::new(point(left, top.max(AROUND)), size(LIST_WIDTH, height))
    }

    /// Where the mouse can be without closing the list: also between it and the ticks.
    pub(super) fn keeps_list(self, at: Point<Pixels>) -> bool {
        let (rail, list) = (self.rail(), self.list());
        let between: Range<_> = rail.right()..list.left();
        let is_between = between.contains(&at.x)
            && at.y >= rail.top().min(list.top())
            && at.y <= rail.bottom().max(list.bottom());
        is_between || rail.contains(&at) || list.contains(&at)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn room(height: f32, prompts: usize) -> Room {
        Room::new(px(height), Ticks::of(prompts))
    }

    #[test]
    fn a_long_chat_has_ticks_of_the_same_size_in_the_middle() {
        let rail = room(600., 150).rail();
        assert_eq!((rail.top(), rail.size.height), (px(204.), px(192.)));
        assert_eq!(room(600., 150).tick_at(point(px(20.), px(204.))), Some(0));
        assert_eq!(room(600., 150).tick_at(point(px(20.), px(395.))), Some(23));
        assert_eq!(room(600., 150).tick_at(point(px(50.), px(300.))), None);
    }

    #[test]
    fn many_ticks_in_a_low_window_get_closer() {
        assert_eq!(room(600., 10).tick(), px(8.));
        assert_eq!(room(600., 10).first_tick(), px(260.));
        assert_eq!(room(120., 24).tick(), px(4.));
        // The mouse can be on it, but not on a tick.
        let above = point(px(20.), px(100.));
        assert!(room(600., 10).rail().contains(&above));
        assert_eq!(room(600., 10).tick_at(above), None);
    }

    #[test]
    fn the_list_is_beside_the_ticks_and_inside_the_chat() {
        let list = room(600., 150).list();
        assert_eq!(list.origin, point(px(48.), px(142.)));
        assert_eq!(list.size, size(px(320.), px(316.)));
        let low = room(240., 150).list();
        assert_eq!((low.top(), low.size.height), (px(8.), px(224.)));
    }

    #[test]
    fn the_mouse_can_go_from_the_ticks_to_the_list() {
        let room = room(600., 150);
        assert!(room.keeps_list(point(px(46.), px(150.))));
        assert!(!room.keeps_list(point(px(20.), px(150.))));
        assert!(!room.keeps_list(point(px(400.), px(300.))));
    }
}
