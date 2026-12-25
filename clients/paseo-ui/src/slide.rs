//! How a sidebar comes over the main area and leaves again.

use std::time::Duration;

use crate::curve::ease;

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

#[cfg(test)]
mod tests {
    use super::*;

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
