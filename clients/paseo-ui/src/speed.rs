//! How fast a finger moves along one line.

use std::collections::VecDeque;
use std::time::Duration;

/// How long the speed looks back.
const WINDOW: Duration = Duration::from_millis(100);
/// A finger that rests this long before it lifts has no speed.
const RESTED: Duration = Duration::from_millis(40);

/// How far the finger moved lately, and when.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Movements(VecDeque<(Duration, f32)>);

impl Movements {
    pub(crate) const fn new() -> Self {
        Self(VecDeque::new())
    }

    pub(crate) fn add(&mut self, by: f32, now: Duration) {
        self.0.push_back((now, by));
        while self
            .0
            .front()
            .is_some_and(|(at, _)| now.saturating_sub(*at) > WINDOW)
        {
            self.0.pop_front();
        }
    }

    /// In points per second.
    pub(crate) fn speed(&self, now: Duration) -> f32 {
        let (Some((first, by)), Some((last, _))) = (self.0.front(), self.0.back()) else {
            return 0.;
        };
        let time = last.saturating_sub(*first);
        if time.is_zero() || now.saturating_sub(*last) > RESTED {
            return 0.;
        }
        // The first movement was over when the time began.
        let way: f32 = self.0.iter().map(|(_, by)| by).sum::<f32>() - by;
        way / time.as_secs_f32()
    }
}
