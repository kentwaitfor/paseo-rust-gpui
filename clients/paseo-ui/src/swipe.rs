//! A finger that pulls the sidebar over the main area, or pushes it away again.

use std::collections::VecDeque;
use std::time::Duration;

use gpui::{App, PlatformInput, TouchEvent, TouchId, TouchPhase, Window, point, px};

/// How far a finger goes before the sidebar follows it.
const FOLLOW_AFTER: f32 = 15.;
/// How far it may go the wrong way before then.
const GIVE_UP_AFTER: f32 = 10.;
/// In points per second. A faster finger decides alone where the sidebar goes.
const FLING: f32 = 500.;
/// Where a finger must start in the app for phones on the web.
pub(crate) const EDGE: f32 = 32.;

/// How long the finger's speed looks back.
const SPEED_WINDOW: Duration = Duration::from_millis(100);
/// A finger that rests this long before it lifts has no speed.
const RESTED: Duration = Duration::from_millis(40);

/// Goes from the first movement of a finger to its last. It looks only at sideways movement.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Swipe {
    opening: bool,
    first: Option<(f32, Duration)>,
    /// Since the finger came down, and then since the sidebar began to follow.
    moved: f32,
    follow: Option<Follow>,
    speed: Speed,
}

/// How fast a finger moves in one direction.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Speed {
    /// How far it moved, and when.
    recent: VecDeque<(Duration, f32)>,
}

impl Speed {
    pub(crate) const fn new() -> Self {
        Self {
            recent: VecDeque::new(),
        }
    }

    pub(crate) fn add(&mut self, by: f32, now: Duration) {
        self.recent.push_back((now, by));
        while self
            .recent
            .front()
            .is_some_and(|(at, _)| now.saturating_sub(*at) > SPEED_WINDOW)
        {
            self.recent.pop_front();
        }
    }

    /// In points per second.
    pub(crate) fn at(&self, now: Duration) -> f32 {
        let (Some((first, by)), Some((last, _))) = (self.recent.front(), self.recent.back()) else {
            return 0.;
        };
        let time = last.saturating_sub(*first);
        if time.is_zero() || now.saturating_sub(*last) > RESTED {
            return 0.;
        }
        // The first movement was over when the time began.
        let way: f32 = self.recent.iter().map(|(_, by)| by).sum::<f32>() - by;
        way / time.as_secs_f32()
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
struct Follow {
    from: f32,
    width: f32,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) enum Step {
    Wait,
    /// This is no swipe of the sidebar.
    GiveUp,
    /// The sidebar is here now, where 0 is outside the window and 1 is all the way in.
    Follow(f32),
}

impl Swipe {
    pub(crate) const fn new(opening: bool) -> Self {
        Self {
            opening,
            first: None,
            moved: 0.,
            follow: None,
            speed: Speed::new(),
        }
    }

    pub(crate) const fn is_followed(&self) -> bool {
        self.follow.is_some()
    }

    /// The first movement. It counts once nothing else wanted it.
    pub(crate) fn start(&mut self, by: f32, now: Duration) {
        self.first = Some((by, now));
    }

    /// Nothing else wanted the first movement.
    pub(crate) fn catch_up(&mut self, place: f32, width: f32) {
        if let Some((by, at)) = self.first.take() {
            self.step(by, at, place, width);
        }
    }

    /// The finger moved. `place` is where the sidebar is, and `width` how wide it is.
    pub(crate) fn step(&mut self, by: f32, now: Duration, place: f32, width: f32) -> Step {
        self.moved += by;
        self.speed.add(by, now);
        if self.follow.is_some() {
            return Step::Follow(self.place(place));
        }
        let ahead = if self.opening {
            self.moved
        } else {
            -self.moved
        };
        if ahead <= -GIVE_UP_AFTER {
            return Step::GiveUp;
        }
        if ahead < FOLLOW_AFTER {
            return Step::Wait;
        }
        self.moved = 0.;
        self.follow = Some(Follow { from: place, width });
        Step::Follow(place)
    }

    fn place(&self, otherwise: f32) -> f32 {
        self.follow.map_or(otherwise, |Follow { from, width }| {
            (from + self.moved / width.max(1.)).clamp(0., 1.)
        })
    }

    /// The finger lifted. Whether the sidebar ends up over the main area.
    pub(crate) fn opens(&self, now: Duration) -> bool {
        let Some(Follow { width, .. }) = self.follow else {
            return !self.opening;
        };
        let speed = self.speed.at(now);
        if speed.abs() > FLING {
            return speed > 0.;
        }
        let place = self.place(0.);
        if self.opening {
            self.moved > width / 3. || place > 0.5
        } else {
            !(self.moved < -width / 3. || place < 0.5)
        }
    }
}

/// GPUI lets a fast finger scroll on after it lifted, and until that is over it takes the next tap
/// for a stop. There is nothing left to scroll after a swipe, so a finger beside the window stops
/// it.
pub(crate) fn end_momentum(window: &mut Window, cx: &mut App) {
    for phase in [TouchPhase::Started, TouchPhase::Cancelled] {
        let finger = TouchEvent {
            id: TouchId(u64::MAX),
            phase,
            position: point(px(-1.), px(-1.)),
            ..TouchEvent::default()
        };
        window.dispatch_event(PlatformInput::Touch(finger), cx);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// How the original's web app moved its sidebar of 390 points for the same fingers.
    fn swipe(opening: bool, steps: &[f32], every: u64) -> (Vec<Option<f32>>, bool) {
        let mut swipe = Swipe::new(opening);
        let start = if opening { 0. } else { 1. };
        let mut now = Duration::ZERO;
        let mut places = Vec::new();
        for by in steps {
            now += Duration::from_millis(every);
            places.push(match swipe.step(*by, now, start, 390.) {
                Step::Follow(place) => Some(((place - 1.) * 390.).round()),
                Step::Wait | Step::GiveUp => None,
            });
        }
        (places, swipe.opens(now))
    }

    #[test]
    fn it_follows_the_finger_as_in_the_original() {
        let (places, opens) = swipe(true, &[10.; 6], 76);
        let expected = [
            None,
            Some(-390.),
            Some(-380.),
            Some(-370.),
            Some(-360.),
            Some(-350.),
        ];
        assert_eq!(places, expected);
        assert!(!opens, "a third of the way is needed");
        assert!(!swipe(true, &[10.; 14], 76).1, "120 of 130 points");
        assert!(swipe(true, &[20.; 10], 46).1);
        let (places, opens) = swipe(false, &[-20.; 10], 46);
        assert_eq!(places[..3], [Some(0.), Some(-20.), Some(-40.)]);
        assert_eq!(places[9], Some(-180.));
        assert!(!opens);
    }

    #[test]
    fn a_fast_finger_decides_alone() {
        assert!(swipe(true, &[15.; 4], 16).1);
        assert!(!swipe(false, &[-15.; 4], 16).1);
        // It turns back at the end.
        let there_and_back = [[20.; 12].as_slice(), &[-15.; 8]].concat();
        assert!(!swipe(true, &there_and_back, 16).1);
    }

    #[test]
    fn a_finger_that_rests_has_no_speed() {
        let mut swipe = Swipe::new(true);
        for step in 1..=4 {
            swipe.step(15., Duration::from_millis(step * 16), 0., 390.);
        }
        assert!(swipe.opens(Duration::from_millis(70)));
        assert!(!swipe.opens(Duration::from_millis(200)));
    }

    #[test]
    fn the_wrong_way_is_no_swipe() {
        assert_eq!(
            Swipe::new(true).step(-10., Duration::ZERO, 0., 390.),
            Step::GiveUp
        );
        assert_eq!(
            Swipe::new(false).step(10., Duration::ZERO, 1., 390.),
            Step::GiveUp
        );
    }
}
