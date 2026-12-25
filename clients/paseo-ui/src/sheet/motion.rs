//! How a sheet moves by itself on a phone.

use std::time::Duration;

/// How stiff the spring is. The original's never swings past its goal, and at 18.26 per second it
/// takes about a third of a second to get there.
const PULL: f32 = 18.257;
/// So close and so slow, nobody sees it move any more.
const CLOSE: f32 = 0.5;
const SLOW: f32 = 5.;

/// A way to a goal, pulled by a spring. Places are distances from the top of the window.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct Glide {
    goal: f32,
    /// How far from the goal it began, and how fast in points per second.
    off: f32,
    speed: f32,
    age: Duration,
}

impl Glide {
    pub(super) const fn at(place: f32) -> Self {
        Self {
            goal: place,
            off: 0.,
            speed: 0.,
            age: Duration::ZERO,
        }
    }

    /// Goes on to another goal from wherever it is, as fast as it is.
    pub(super) fn to(self, goal: f32) -> Self {
        self.thrown(self.place(), self.speed_now(), goal)
    }

    /// Goes to a goal from where a finger let go of it.
    pub(super) fn thrown(self, from: f32, speed: f32, goal: f32) -> Self {
        Self {
            goal,
            off: from - goal,
            speed,
            age: Duration::ZERO,
        }
    }

    pub(super) const fn goal(self) -> f32 {
        self.goal
    }

    pub(super) fn after(self, time: Duration) -> Self {
        let later = Self {
            age: self.age + time,
            ..self
        };
        if later.is_moving() {
            later
        } else {
            Self::at(self.goal)
        }
    }

    pub(super) fn is_moving(self) -> bool {
        (self.place() - self.goal).abs() > CLOSE || self.speed_now().abs() > SLOW
    }

    pub(super) fn place(self) -> f32 {
        let time = self.age.as_secs_f32();
        let push = self.speed + PULL * self.off;
        self.goal + (self.off + push * time) * (-PULL * time).exp()
    }

    fn speed_now(self) -> f32 {
        let time = self.age.as_secs_f32();
        let push = self.speed + PULL * self.off;
        (self.speed - PULL * push * time) * (-PULL * time).exp()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn after(millis: u64, glide: Glide) -> f32 {
        glide.after(Duration::from_millis(millis)).place()
    }

    /// Measured in the original on a phone that is 844 high: how far the sheet still had to go, and
    /// 101 and 260 milliseconds later.
    #[test]
    fn it_opens_as_fast_as_the_original() {
        let opening = Glide::at(844.).to(168.8);
        let left = |millis| after(millis, opening) - 168.8;
        // The first picture came when it had 615.4 to go.
        let first = (0..100).find(|millis| left(*millis) <= 615.4).unwrap();
        assert!(
            (left(first + 101) - 202.6).abs() < 20.,
            "{}",
            left(first + 101)
        );
        assert!(
            (left(first + 260) - 20.4).abs() < 4.,
            "{}",
            left(first + 260)
        );
    }

    #[test]
    fn it_keeps_its_speed_when_it_turns_and_then_rests() {
        let opening = Glide::at(800.).to(100.).after(Duration::from_millis(80));
        let turned = opening.to(800.);
        assert_eq!(turned.place(), opening.place());
        assert!(after(5, turned) < turned.place());
        let end = turned.after(Duration::from_secs(2));
        assert_eq!((end.place(), end.is_moving()), (800., false));
    }
}
