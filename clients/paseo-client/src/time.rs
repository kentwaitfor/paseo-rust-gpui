//! Time, as callers tell it, and the timers that wait for it.

use std::collections::BTreeMap;
use std::time::Duration;

/// A moment on two clocks. They part when the system sleeps or somebody sets the time.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Moment {
    /// Since any fixed point, such as the start of the program. Never goes back.
    pub steady: Duration,
    /// Since 1970. Goes on while the system sleeps.
    pub wall: Duration,
}

/// Timers by what they are for. Those due at the same time go off in the order they were set.
#[derive(Debug)]
pub(crate) struct Timers<K> {
    set: BTreeMap<(Duration, u64), K>,
    next: u64,
}

impl<K> Default for Timers<K> {
    fn default() -> Self {
        Self {
            set: BTreeMap::new(),
            next: 0,
        }
    }
}

impl<K: PartialEq> Timers<K> {
    /// Sets a timer, in place of any other for the same thing.
    pub fn set(&mut self, now: Moment, after: Duration, what: K) {
        self.cancel(&what);
        self.set
            .insert((now.steady.saturating_add(after), self.next), what);
        self.next += 1;
    }

    pub fn cancel(&mut self, what: &K) {
        self.set.retain(|_, other| other != what);
    }

    pub fn is_set(&self, what: &K) -> bool {
        self.set.values().any(|other| other == what)
    }

    /// When the next one goes off, on the steady clock.
    pub fn next(&self) -> Option<Duration> {
        self.set.keys().next().map(|(due, _)| *due)
    }

    pub fn take_due(&mut self, now: Moment) -> Option<K> {
        let first = self.set.first_entry()?;
        (first.key().0 <= now.steady).then(|| first.remove())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(seconds: u64) -> Moment {
        let time = Duration::from_secs(seconds);
        Moment {
            steady: time,
            wall: time,
        }
    }

    #[test]
    fn timers_go_off_in_order_and_only_when_due() {
        let mut timers = Timers::default();
        timers.set(at(0), Duration::from_secs(2), "late");
        timers.set(at(0), Duration::from_secs(1), "first");
        timers.set(at(0), Duration::from_secs(1), "second");
        assert_eq!(timers.next(), Some(Duration::from_secs(1)));
        assert_eq!(timers.take_due(at(0)), None);
        assert_eq!(timers.take_due(at(1)), Some("first"));
        assert_eq!(timers.take_due(at(1)), Some("second"));
        assert_eq!(timers.take_due(at(1)), None);
        timers.set(at(1), Duration::from_secs(5), "late");
        assert_eq!(timers.take_due(at(2)), None);
        assert!(timers.is_set(&"late"));
        timers.cancel(&"late");
        assert_eq!(timers.next(), None);
    }
}
