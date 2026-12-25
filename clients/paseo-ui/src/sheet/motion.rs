//! How a sheet comes up from the end of the window, follows a finger, and stops. What it does here
//! was read from and measured in Paseo's own sheet, which is a library by Gorhom.

use std::time::Duration;

/// Per second. The spring is so damped that it never swings.
const SPRING: f32 = 18.257_418;
/// It has arrived when it is this close, in points.
const CLOSE_ENOUGH: f32 = 0.04;
/// How far ahead a finger's speed looks, in seconds.
const THROW: f32 = 0.2;
const RESISTANCE: f32 = 2.5;
/// How far a finger goes before the sheet follows it.
const FOLLOW_AFTER: f32 = 10.;

/// How much of the sheet is in the window, in points, and where that goes.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct Motion {
    from: f32,
    /// Upwards, in points per second.
    speed: f32,
    to: f32,
    age: Duration,
}

impl Motion {
    pub(super) const fn at(place: f32) -> Self {
        Self {
            from: place,
            speed: 0.,
            to: place,
            age: Duration::ZERO,
        }
    }

    pub(super) fn towards(self, to: f32) -> Self {
        self.thrown(to, 0.)
    }

    /// Goes on from where a finger let go of it. A speed away from `to` is lost.
    pub(super) fn thrown(self, to: f32, speed: f32) -> Self {
        let from = self.place();
        let speed = if speed * (to - from) < 0. { 0. } else { speed };
        Self {
            from,
            speed,
            to,
            age: Duration::ZERO,
        }
    }

    pub(super) fn after(self, time: Duration) -> Self {
        Self {
            age: self.age + time,
            ..self
        }
    }

    pub(super) const fn goal(self) -> f32 {
        self.to
    }

    fn rest(self) -> f32 {
        let way = self.from - self.to;
        let time = self.age.as_secs_f32();
        let rest = (-SPRING * time).exp() * (way + (self.speed + SPRING * way) * time);
        // It stops there also when it was thrown so hard that it would go beyond.
        if rest * way < 0. { 0. } else { rest }
    }

    pub(super) fn is_moving(self) -> bool {
        self.rest().abs() > CLOSE_ENOUGH
    }

    pub(super) fn place(self) -> f32 {
        if self.is_moving() {
            self.to + self.rest()
        } else {
            self.to
        }
    }
}

/// A finger or a mouse button that is down on the sheet.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct Hold {
    /// Upwards, since it went down or since the sheet began to follow.
    moved: f32,
    /// What was in the window when the sheet began to follow.
    from: Option<f32>,
}

impl Hold {
    pub(super) const fn new() -> Self {
        Self {
            moved: 0.,
            from: None,
        }
    }

    pub(super) const fn is_followed(self) -> bool {
        self.from.is_some()
    }

    /// `highest` is the last place where the sheet stops, and `scrolled` how far what it holds has
    /// scrolled. The result is where the sheet is now, if it follows.
    pub(super) fn step(
        &mut self,
        up: f32,
        place: f32,
        highest: f32,
        scrolled: f32,
        scrolls: bool,
    ) -> Option<f32> {
        self.moved += up;
        let Some(from) = self.from else {
            if self.moved.abs() >= FOLLOW_AFTER {
                self.moved = 0.;
                self.from = Some(place);
            }
            return None;
        };
        // First the content goes back to its top.
        let wanted = from + self.moved + scrolled;
        Some(if wanted <= highest {
            wanted.max(0.)
        } else if scrolls {
            highest
        } else {
            highest + (1. + wanted - highest).sqrt() * RESISTANCE
        })
    }
}

/// The place of all `stops` where a sheet goes that was let go at `place`.
pub(super) fn stop_after(place: f32, speed: f32, stops: &[f32]) -> f32 {
    let ahead = place + THROW * speed;
    let nearest = |best: f32, stop: f32| {
        if (ahead - stop).abs() < (ahead - best).abs() {
            stop
        } else {
            best
        }
    };
    stops.iter().copied().fold(0., nearest)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The top of the original's sheet in a window of 844 points, by milliseconds, first while it
    /// opened to 60 % and then while it closed.
    #[test]
    fn it_moves_as_in_the_original() {
        let opening = [
            (0, 826.8),
            (17, 784.),
            (33, 729.8),
            (51, 673.2),
            (67, 619.3),
            (83, 570.9),
            (100, 528.5),
            (150, 436.6),
            (217, 375.8),
            (300, 348.4),
            (450, 338.6),
        ];
        // The first picture was a little after the start.
        let start = 16;
        for (time, top) in opening {
            let motion = Motion::at(0.).towards(506.4);
            let place = motion.after(Duration::from_millis(start + time)).place();
            assert!((844. - place - top).abs() < 6., "{time}: {}", 844. - place);
        }
        let closing = Motion::at(506.4).towards(0.);
        assert!(closing.after(Duration::from_millis(500)).is_moving());
        let done = closing.after(Duration::from_millis(700));
        assert_eq!((done.is_moving(), done.place()), (false, 0.));
    }

    #[test]
    fn a_thrown_sheet_does_not_go_beyond_its_stop() {
        let motion = Motion::at(400.).thrown(506.4, 9000.);
        for time in 1..100 {
            let place = motion.after(Duration::from_millis(time * 10)).place();
            assert!((400. ..=506.4).contains(&place), "{place}");
        }
    }

    /// Measured with the original's form for a direct connection: how far it still had to go to
    /// 80 %, and 101 and 260 milliseconds later.
    #[test]
    fn a_form_opens_as_in_the_original() {
        let opening = Motion::at(0.).towards(675.2);
        let left = |millis| 675.2 - opening.after(Duration::from_millis(millis)).place();
        // The first picture came when it had 615.4 to go.
        let first = (0..100).find(|millis| left(*millis) <= 615.4);
        let first = first.expect("it moves");
        assert!((left(first + 101) - 202.6).abs() < 20.);
        assert!((left(first + 260) - 20.4).abs() < 4.);
    }

    /// The original stops the spring before it starts another one.
    #[test]
    fn it_turns_around_from_where_it_is() {
        let opening = Motion::at(0.).towards(700.);
        let opening = opening.after(Duration::from_millis(80));
        for turned in [opening.towards(0.), opening.thrown(0., 900.)] {
            assert_eq!(turned.place(), opening.place());
            let next = turned.after(Duration::from_millis(5)).place();
            assert!(next < turned.place());
            let end = turned.after(Duration::from_secs(2));
            assert_eq!((end.place(), end.is_moving()), (0., false));
        }
    }

    /// Measured in the original: 64 points above the highest stop it moved by 20.
    #[test]
    fn it_resists_above_the_highest_stop() {
        let mut hold = Hold::new();
        hold.step(10., 776.5, 776.5, 0., false);
        let place = hold.step(64., 776.5, 776.5, 0., false);
        assert!((place.expect("it follows") - 776.5 - 20.16).abs() < 0.01);
    }

    #[test]
    fn it_stops_where_the_finger_threw_it() {
        let stops = [506., 760.];
        assert_eq!(stop_after(500., 0., &stops), 506.);
        assert_eq!(stop_after(640., 0., &stops), 760.);
        assert_eq!(stop_after(500., 1000., &stops), 760.);
        assert_eq!(stop_after(300., 0., &stops), 506.);
        assert_eq!(stop_after(500., -1300., &stops), 0.);
    }

    #[test]
    fn it_follows_a_finger_only_after_a_while() {
        let mut hold = Hold::new();
        let mut step = |up, scrolled, scrolls| hold.step(up, 500., 760., scrolled, scrolls);
        assert_eq!(step(-6., 0., false), None);
        assert_eq!(step(-6., 0., false), None);
        assert_eq!(step(-10., 0., false), Some(490.));
        assert_eq!(step(30., 0., false), Some(520.));
        assert_eq!(step(255., 0., false), Some(770.));
        assert_eq!(step(0., 0., true), Some(760.));
        assert_eq!(step(-20., 5., true), Some(760.));
        assert_eq!(step(-20., 0., true), Some(735.));
        assert_eq!(step(-2000., 0., true), Some(0.));
    }
}
