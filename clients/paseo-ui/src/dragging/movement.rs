//! Where the items of a list are while one of them is dragged, as dnd-kit has it, which Paseo uses.

use std::time::Duration;

use crate::curve::ease;

/// How long an item takes to make room.
const DURATION: Duration = Duration::from_millis(200);
/// So much of what scrolls, at both ends, scrolls it while the pointer is there.
const SCROLLING_PART: f32 = 0.2;
/// At the very end, this far at a time.
const FASTEST: f32 = 10.;
const SCROLLING_EVERY: Duration = Duration::from_millis(5);

/// Where an item is in what scrolls.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct Span {
    pub(super) top: f32,
    pub(super) height: f32,
}

impl Span {
    const fn end(self) -> f32 {
        self.top + self.height
    }

    fn middle(self) -> f32 {
        self.top + self.height / 2.
    }
}

/// How far the pointer went, and what scrolled below it.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
struct Pull {
    pointer: f32,
    scrolled: f32,
    went_up: bool,
    went_down: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub(super) struct Movement {
    spans: Vec<Span>,
    held: usize,
    /// Whose place it takes.
    over: usize,
    pull: Pull,
    ways: Vec<Way>,
    now: Duration,
}

impl Movement {
    /// `spans` are those of all items, and one of them is `held`.
    pub(super) fn new(spans: Vec<Span>, held: usize, now: Duration) -> Self {
        Self {
            ways: vec![Way::default(); spans.len()],
            spans,
            held,
            over: held,
            pull: Pull::default(),
            now,
        }
    }

    pub(super) const fn held(&self) -> usize {
        self.held
    }

    pub(super) const fn over(&self) -> usize {
        self.over
    }

    /// The place that the held one leaves open.
    pub(super) fn room(&self) -> Span {
        self.spans[self.held]
    }

    /// Where the held one is, below the first item.
    pub(super) fn place_of_held(&self) -> f32 {
        self.room().top - self.spans[0].top + self.pull.pointer + self.pull.scrolled
    }

    /// How far another one is from its place.
    pub(super) fn shift(&self, item: usize) -> f32 {
        self.ways[item].at(self.now)
    }

    /// It can be higher as soon as it is held.
    pub(super) fn measure_held(&mut self, height: f32) -> bool {
        let more = height - self.room().height;
        if more.abs() < 0.01 {
            return false;
        }
        self.spans[self.held].height = height;
        for span in &mut self.spans[self.held + 1..] {
            span.top += more;
        }
        self.follow();
        true
    }

    /// The pointer is this far from where it started.
    pub(super) fn pull(&mut self, by: f32) {
        self.pull.went_up |= by < self.pull.pointer;
        self.pull.went_down |= by > self.pull.pointer;
        self.pull.pointer = by;
        self.follow();
    }

    /// What it is in scrolled this far since the start.
    pub(super) fn scrolled(&mut self, by: f32) {
        self.pull.scrolled = by;
        self.follow();
    }

    fn follow(&mut self) {
        let middle = self.spans[self.held].middle() + self.pull.pointer + self.pull.scrolled;
        let distance = |span: &Span| (span.middle() - middle).abs();
        let places = self.spans.iter().map(distance).enumerate();
        let nearest = places.min_by(|(_, a), (_, b)| a.total_cmp(b));
        self.over = nearest.map_or(self.held, |(place, _)| place);
        for item in 0..self.ways.len() {
            let goal = self.goal(item);
            self.ways[item].turn(goal, self.now);
        }
    }

    /// The held one comes to the place that the others leave for it.
    fn goal(&self, item: usize) -> f32 {
        let (held, over) = (self.held, self.over);
        let height = self.spans[held].height;
        let gap = |before: usize| self.spans[before + 1].top - self.spans[before].end();
        if (held + 1..=over).contains(&item) {
            -height - gap(item - 1)
        } else if (over..held).contains(&item) {
            height + gap(item)
        } else {
            0.
        }
    }

    /// Lets time pass. Whether anything still moves.
    pub(super) fn advance(&mut self, now: Duration) -> bool {
        self.now = now;
        self.ways.iter().any(|way| way.is_moving(now))
    }

    /// How far to scroll while this much time passes, if the pointer is `at` this place in what
    /// is `height` high.
    pub(super) fn scroll(&self, at: f32, height: f32, time: Duration) -> f32 {
        let part = height * SCROLLING_PART;
        if part <= 0. {
            return 0.;
        }
        let speed = if at <= part && self.pull.went_up {
            -(part - at)
        } else if at >= height - part && self.pull.went_down {
            at - (height - part)
        } else {
            0.
        };
        speed / part * FASTEST * time.as_secs_f32() / SCROLLING_EVERY.as_secs_f32()
    }
}

/// How something moves in a browser that is told where to go, also while it still moves.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
struct Way {
    from: f32,
    to: f32,
    start: Duration,
    length: Duration,
    /// Turning back takes as long as the way until then took. From where, and how much of a whole
    /// way that is.
    turned: (f32, f32),
}

impl Way {
    fn is_moving(self, now: Duration) -> bool {
        now < self.start + self.length
    }

    fn eased(self, now: Duration) -> f32 {
        if !self.is_moving(now) {
            return 1.;
        }
        let age = now.saturating_sub(self.start);
        ease(age.as_secs_f32() / self.length.as_secs_f32())
    }

    fn at(self, now: Duration) -> f32 {
        self.from + (self.to - self.from) * self.eased(now)
    }

    fn turn(&mut self, to: f32, now: Duration) {
        if self.to.to_bits() == to.to_bits() || (self.to - to).abs() < 0.01 {
            return;
        }
        let (start, part) = self.turned;
        let is_back = self.is_moving(now) && (to - start).abs() < 0.01;
        let part = match is_back {
            true => self.eased(now) * part + 1. - part,
            false => 1.,
        };
        *self = Self {
            from: self.at(now),
            to,
            start: now,
            length: DURATION.mul_f32(part.clamp(0., 1.)),
            turned: (self.to, part),
        };
        if !is_back {
            self.turned.0 = self.from;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const fn ms(time: u64) -> Duration {
        Duration::from_millis(time)
    }

    /// Three items of different heights with a space of 2 between them.
    fn started(held: usize) -> Movement {
        let span = |top, height| Span { top, height };
        let spans = vec![span(100., 36.), span(138., 54.), span(194., 36.)];
        Movement::new(spans, held, ms(0))
    }

    fn shifts(movement: &Movement) -> [f32; 3] {
        [0, 1, 2].map(|item| movement.shift(item).round())
    }

    #[test]
    fn others_make_room_for_the_held_one() {
        let mut movement = started(0);
        movement.pull(23.);
        assert_eq!(movement.over(), 0);
        movement.pull(24.);
        assert_eq!((movement.over(), movement.place_of_held()), (1, 24.));
        assert!(movement.advance(ms(100)));
        assert_eq!(shifts(&movement), [0., -30., 0.]);
        assert!(!movement.advance(ms(200)));
        assert_eq!(shifts(&movement), [0., -38., 0.]);
        movement.pull(300.);
        movement.advance(ms(400));
        assert_eq!((movement.over(), shifts(&movement)), (2, [0., -38., -38.]));

        let mut movement = started(2);
        movement.pull(-20.);
        movement.scrolled(-70.);
        movement.advance(ms(200));
        assert_eq!((movement.over(), shifts(&movement)), (0, [38., 38., 0.]));
    }

    #[test]
    fn turning_back_takes_only_as_long_as_the_way_until_then() {
        let mut movement = started(0);
        movement.pull(30.);
        movement.advance(ms(50));
        let there = movement.shift(1);
        movement.pull(0.);
        assert_eq!(movement.shift(1).to_bits(), there.to_bits());
        let part = there / -38.;
        assert!((0.1..0.9).contains(&part));
        let end = ms(50) + ms(200).mul_f32(part);
        assert!(movement.advance(end - ms(1)));
        assert!(!movement.advance(end + ms(1)));
        assert_eq!(shifts(&movement), [0.; 3]);
    }

    #[test]
    fn a_higher_one_needs_more_room() {
        let mut movement = started(1);
        assert!(movement.measure_held(56.));
        assert!(!movement.measure_held(56.));
        movement.pull(80.);
        movement.advance(ms(200));
        assert_eq!((movement.over(), shifts(&movement)), (2, [0., 0., -58.]));
        assert_eq!(movement.room().height.to_bits(), 56_f32.to_bits());
    }

    #[test]
    fn it_scrolls_near_the_ends_and_only_where_the_pointer_went() {
        let mut movement = started(1);
        let scroll = |movement: &Movement, at| movement.scroll(at, 500., ms(10)).round();
        assert_eq!(scroll(&movement, 500.), 0.);
        movement.pull(5.);
        assert_eq!(
            [400., 450., 500., 520.].map(|at| scroll(&movement, at)),
            [0., 10., 20., 24.]
        );
        assert_eq!(scroll(&movement, 0.), 0.);
        movement.pull(4.);
        assert_eq!(
            [100., 50., 0.].map(|at| scroll(&movement, at)),
            [0., -10., -20.]
        );
    }
}
