//! A finger that pulls the sidebar or the explorer over the main area, or pushes it away again.

use std::time::Duration;

use crate::layout::Overlay;
use crate::speed::Movements;

/// How far a finger goes before the sidebar follows it.
const FOLLOW_AFTER: f32 = 15.;
/// How far it may go the wrong way before then.
const GIVE_UP_AFTER: f32 = 10.;
/// In points per second. A faster finger decides alone where the sidebar goes.
const FLING: f32 = 500.;
/// Where a finger must start in the app for phones on the web.
pub(crate) const EDGE: f32 = 32.;

/// Goes from the first movement of a finger to its last. It looks only at sideways movement.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Swipe {
    over: Overlay,
    opening: bool,
    first: Option<(f32, Duration)>,
    /// Since the finger came down, and then since the sidebar began to follow.
    moved: f32,
    follow: Option<Follow>,
    recent: Movements,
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
    /// Pulls `over` into the window.
    pub(crate) const fn opening(over: Overlay) -> Self {
        Self::new(over, true)
    }

    /// Pushes `over` out of it.
    pub(crate) const fn closing(over: Overlay) -> Self {
        Self::new(over, false)
    }

    const fn new(over: Overlay, opening: bool) -> Self {
        Self {
            over,
            opening,
            first: None,
            moved: 0.,
            follow: None,
            recent: Movements::new(),
        }
    }

    pub(crate) const fn over(&self) -> Overlay {
        self.over
    }

    /// The explorer comes from the other side, and all the rest is the same.
    const fn inwards(&self, by: f32) -> f32 {
        match self.over {
            Overlay::Explorer => -by,
            Overlay::Sidebar | Overlay::None => by,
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
        let by = self.inwards(by);
        self.moved += by;
        self.recent.add(by, now);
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
        let speed = self.recent.speed(now);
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

#[cfg(test)]
mod tests {
    use super::*;

    /// How the original's web app moved its sidebar of 390 points for the same fingers.
    fn swipe(opening: bool, steps: &[f32], every: u64) -> (Vec<Option<f32>>, bool) {
        let mut swipe = Swipe::new(Overlay::Sidebar, opening);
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
        let mut swipe = Swipe::opening(Overlay::Sidebar);
        for step in 1..=4 {
            swipe.step(15., Duration::from_millis(step * 16), 0., 390.);
        }
        assert!(swipe.opens(Duration::from_millis(70)));
        assert!(!swipe.opens(Duration::from_millis(200)));
    }

    #[test]
    fn the_wrong_way_is_no_swipe() {
        assert_eq!(
            Swipe::opening(Overlay::Sidebar).step(-10., Duration::ZERO, 0., 390.),
            Step::GiveUp
        );
        assert_eq!(
            Swipe::closing(Overlay::Sidebar).step(10., Duration::ZERO, 1., 390.),
            Step::GiveUp
        );
    }

    #[test]
    fn the_explorer_comes_from_the_other_side() {
        let mut swipe = Swipe::opening(Overlay::Explorer);
        assert_eq!(swipe.step(-20., Duration::ZERO, 0., 390.), Step::Follow(0.));
        let half = swipe.step(-195., Duration::from_millis(200), 0., 390.);
        assert_eq!(half, Step::Follow(0.5));
        assert!(swipe.opens(Duration::from_secs(1)));
        assert_eq!(
            Swipe::opening(Overlay::Explorer).step(10., Duration::ZERO, 0., 390.),
            Step::GiveUp
        );
    }
}
