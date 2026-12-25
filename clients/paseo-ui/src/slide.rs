//! How a sidebar comes over the main area and leaves again.

use std::time::Duration;

/// How long the whole way takes.
const DURATION: Duration = Duration::from_millis(220);

/// The way from one place to another, where 0 is outside the window and 1 is all the way in.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Slide {
    from: f32,
    to: f32,
    /// How long it has been moving.
    age: Duration,
}

impl Slide {
    pub(crate) const OUT: Self = Self::at(0.);

    const fn at(place: f32) -> Self {
        Self {
            from: place,
            to: place,
            age: DURATION,
        }
    }

    /// Turns to another goal from wherever it is.
    pub(crate) fn towards(self, open: bool) -> Self {
        let to = if open { 1. } else { 0. };
        if self.to == to {
            return self;
        }
        Self {
            from: self.place(),
            to,
            age: Duration::ZERO,
        }
    }

    /// Where a finger holds it.
    pub(crate) const fn held(self, place: f32) -> Self {
        Self {
            from: place,
            to: self.to,
            age: Duration::ZERO,
        }
    }

    /// Goes on from where the finger let go of it, which takes as long as the whole way.
    pub(crate) fn released(self, open: bool) -> Self {
        Self {
            to: if open { 1. } else { 0. },
            ..self.held(self.place())
        }
    }

    /// Arrives at once.
    pub(crate) const fn arrived(self) -> Self {
        Self::at(self.to)
    }

    pub(crate) fn is_opening(self) -> bool {
        self.to > 0.
    }

    pub(crate) fn after(self, time: Duration) -> Self {
        Self {
            age: (self.age + time).min(DURATION),
            ..self
        }
    }

    pub(crate) fn is_moving(self) -> bool {
        self.age < DURATION
    }

    pub(crate) fn place(self) -> f32 {
        if !self.is_moving() {
            return self.to;
        }
        let time = self.age.as_secs_f32() / DURATION.as_secs_f32();
        self.from + (self.to - self.from) * ease(time)
    }
}

/// The curve that browsers call `ease`.
pub(crate) fn ease(time: f32) -> f32 {
    bezier([0.25, 0.1], [0.25, 1.], time)
}

/// The curve that browsers call `ease-out`.
pub(crate) fn ease_out(time: f32) -> f32 {
    bezier([0., 0.], [0.58, 1.], time)
}

/// As `ease-in` in a browser.
pub(crate) fn ease_in(time: f32) -> f32 {
    bezier([0.42, 0.], [1., 1.], time)
}

/// A curve from (0, 0) to (1, 1) that is drawn towards two points.
fn bezier([x1, y1]: [f32; 2], [x2, y2]: [f32; 2], time: f32) -> f32 {
    let curve = |one: f32, two: f32, at: f32| {
        let rest = 1. - at;
        3. * rest * rest * at * one + 3. * rest * at * at * two + at * at * at
    };
    let (mut low, mut high) = (0_f32, 1_f32);
    for _ in 0..20 {
        let middle = (low + high) / 2.;
        if curve(x1, x2, middle) < time {
            low = middle;
        } else {
            high = middle;
        }
    }
    curve(y1, y2, low)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_follows_the_curve_that_browsers_call_ease() {
        // What a browser computes for `transition-timing-function: ease`.
        for (time, place) in [
            (0., 0.),
            (0.25, 0.4085),
            (0.5, 0.8024),
            (0.75, 0.9604),
            (1., 1.),
        ] {
            assert!((ease(time) - place).abs() < 0.001, "{time}: {}", ease(time));
        }
    }

    #[test]
    fn it_turns_around_where_it_is() {
        let opening = Slide::OUT.towards(true).after(DURATION / 4);
        let closing = opening.towards(false);
        assert_eq!(closing.place(), opening.place());
        assert_eq!(closing.after(DURATION).place(), 0.);
        assert!(!closing.after(DURATION).is_moving());
        assert_eq!(opening.towards(true), opening);
    }
}
