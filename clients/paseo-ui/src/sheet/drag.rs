//! What a finger does with a sheet on a phone. Places are distances from the top of the window.

use std::time::Duration;

use crate::speed::Movements;

/// How far a finger goes before the sheet follows it.
const FOLLOW_AFTER: f32 = 10.;
/// How long a thrown sheet flies on, in seconds.
const FLIGHT: f32 = 0.2;

/// Where a sheet can rest.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct Stops {
    /// The least and the most that it covers.
    pub(super) low: f32,
    pub(super) high: f32,
    /// Below the window.
    pub(super) closed: f32,
}

impl Stops {
    /// It covers these parts of the window.
    pub(super) fn new([low, high]: [f32; 2], window: f32) -> Self {
        Self {
            low: window * (1. - low),
            high: window * (1. - high),
            closed: window,
        }
    }

    /// Where a sheet ends that is let go here.
    pub(super) fn nearest(&self, place: f32, speed: f32) -> f32 {
        let goal = place + FLIGHT * speed;
        let far = |stop: &f32| (goal - stop).abs();
        [self.high, self.low, self.closed]
            .into_iter()
            .min_by(|one, two| far(one).total_cmp(&far(two)))
            .unwrap_or(self.closed)
    }

    /// Above the highest stop the sheet follows less and less. It begins with a small jump, as in the
    /// original.
    fn held(&self, place: f32) -> f32 {
        let above = self.high - place;
        if above > 0. {
            self.high - (1. + above).sqrt() * 2.5
        } else {
            place.min(self.closed)
        }
    }
}

/// A finger or a pressed mouse that began on a sheet.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct Drag {
    moved: f32,
    /// Where the sheet was when it began to follow.
    from: Option<f32>,
    recent: Movements,
}

impl Drag {
    pub(super) const fn new() -> Self {
        Self {
            moved: 0.,
            from: None,
            recent: Movements::new(),
        }
    }

    pub(super) const fn is_followed(&self) -> bool {
        self.from.is_some()
    }

    /// It moved down by so much, while the sheet is at `place`. Where the sheet goes, once it
    /// follows.
    pub(super) fn step(
        &mut self,
        by: f32,
        now: Duration,
        place: f32,
        stops: &Stops,
    ) -> Option<f32> {
        self.moved += by;
        self.recent.add(by, now);
        if self.from.is_none() && self.moved.abs() > FOLLOW_AFTER {
            self.moved = 0.;
            self.from = Some(place);
        }
        self.from.map(|from| stops.held(from + self.moved))
    }

    pub(super) fn speed(&self, now: Duration) -> f32 {
        self.recent.speed(now)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const PHONE: Stops = Stops {
        low: 168.8,
        high: 67.5,
        closed: 844.,
    };

    #[test]
    fn it_follows_after_ten_points_and_counts_from_there() {
        let mut drag = Drag::new();
        let mut step = |by| drag.step(by, Duration::ZERO, 168.8, &PHONE);
        assert_eq!((step(6.), step(4.)), (None, None));
        assert_eq!((step(1.), step(30.)), (Some(168.8), Some(198.8)));
    }

    /// Measured in the original: 64 points above the highest stop it moved by 20.
    #[test]
    fn it_resists_above_the_highest_stop() {
        assert!((PHONE.high - PHONE.held(PHONE.high - 64.) - 20.16).abs() < 0.01);
        assert_eq!(PHONE.held(900.), 844.);
    }

    #[test]
    fn it_flies_on_to_the_nearest_stop() {
        assert_eq!(PHONE.nearest(200., 0.), PHONE.low);
        assert_eq!(PHONE.nearest(200., -600.), PHONE.high);
        assert_eq!(PHONE.nearest(200., 2000.), PHONE.closed);
        assert_eq!(PHONE.nearest(600., 0.), PHONE.closed);
    }
}
