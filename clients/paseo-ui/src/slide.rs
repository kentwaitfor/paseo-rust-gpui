//! How a sidebar comes over the main area and leaves again.

use std::time::Duration;

use crate::layout::Overlay;

/// How long the whole way takes.
const DURATION: Duration = Duration::from_millis(220);

/// The way from one place to another. At 0 nothing is over the main area, at -1 the sidebar at the
/// left, and at 1 the explorer at the right.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Slide {
    from: f32,
    goal: Overlay,
    /// How long it has been moving.
    age: Duration,
}

const fn place_of(overlay: Overlay) -> f32 {
    match overlay {
        Overlay::None => 0.,
        Overlay::Sidebar => -1.,
        Overlay::Explorer => 1.,
    }
}

impl Slide {
    pub(crate) const fn at(overlay: Overlay) -> Self {
        Self {
            from: place_of(overlay),
            goal: overlay,
            age: DURATION,
        }
    }

    /// Turns to another goal from wherever it is.
    pub(crate) fn towards(self, goal: Overlay) -> Self {
        if self.goal == goal {
            return self;
        }
        Self {
            from: self.place(),
            goal,
            age: Duration::ZERO,
        }
    }

    /// Where a finger holds `overlay`, from 0 outside the window to 1 all the way in.
    pub(crate) const fn held(self, overlay: Overlay, how_far: f32) -> Self {
        Self {
            from: place_of(overlay) * how_far,
            goal: self.goal,
            age: Duration::ZERO,
        }
    }

    /// Goes on from where the finger let go of it, which takes as long as the whole way.
    pub(crate) fn released(self, goal: Overlay) -> Self {
        Self {
            from: self.place(),
            goal,
            age: Duration::ZERO,
        }
    }

    /// Arrives at once.
    pub(crate) const fn arrived(self) -> Self {
        Self::at(self.goal)
    }

    pub(crate) const fn goal(self) -> Overlay {
        self.goal
    }

    /// How much of `overlay` is in the window, from 0 to 1.
    pub(crate) fn how_far(self, overlay: Overlay) -> f32 {
        (self.place() * place_of(overlay)).max(0.)
    }

    /// Whether the other side is in the window.
    pub(crate) fn is_beyond(self, overlay: Overlay) -> bool {
        self.place() * place_of(overlay) < 0.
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

    fn place(self) -> f32 {
        let to = place_of(self.goal);
        if !self.is_moving() {
            return to;
        }
        let time = self.age.as_secs_f32() / DURATION.as_secs_f32();
        self.from + (to - self.from) * ease(time)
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

/// The curve with which things come that cover the window.
pub fn ease_out_cubic(time: f32) -> f32 {
    bezier([0.215, 0.61], [0.355, 1.], time)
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
        let opening = Slide::at(Overlay::None)
            .towards(Overlay::Explorer)
            .after(DURATION / 4);
        let closing = opening.towards(Overlay::None);
        assert_eq!(closing.place(), opening.place());
        assert_eq!(closing.after(DURATION).place(), 0.);
        assert!(!closing.after(DURATION).is_moving());
        assert_eq!(opening.how_far(Overlay::Sidebar), 0.);
        assert!(opening.is_beyond(Overlay::Sidebar));
        assert_eq!(opening.towards(Overlay::Explorer), opening);
    }
}
