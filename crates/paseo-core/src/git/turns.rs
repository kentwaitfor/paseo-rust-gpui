//! Which Git command runs next, so that they don't take the whole machine.

use std::collections::VecDeque;
use std::num::NonZeroUsize;
use std::time::{Duration, Instant};

const SECOND: Duration = Duration::from_secs(1);

/// How many Git commands there may be.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Limits {
    pub at_once: NonZeroUsize,
    /// How many may start within any second.
    pub per_second: NonZeroUsize,
}

impl Default for Limits {
    fn default() -> Self {
        let [Some(at_once), Some(per_second)] = [8, 64].map(NonZeroUsize::new) else {
            unreachable!("both are more than zero");
        };
        Self {
            at_once,
            per_second,
        }
    }
}

/// Who waits for a command. The first ones go first.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Urgency {
    /// The user waits for something that takes many commands.
    High,
    Normal,
    /// Nobody waits. The daemon looks by itself.
    Background,
}

/// The commands that wait. `T` calls one of them.
#[derive(Debug)]
pub struct Turns<T> {
    pub limits: Limits,
    /// By urgency.
    waiting: [VecDeque<T>; 3],
    running: usize,
    /// When the last ones started, the oldest first.
    starts: VecDeque<Instant>,
}

/// What can happen now.
#[derive(Debug, PartialEq, Eq)]
pub enum Turn<T> {
    /// This one starts, and runs until [`Turns::ended`].
    Of(T),
    /// Too many started just before. Whoever is most urgent then can start at this time.
    Later(Instant),
    /// Nobody waits, or there is no room.
    Nobody,
}

impl<T> Turns<T> {
    pub fn new(limits: Limits) -> Self {
        Self {
            limits,
            waiting: Default::default(),
            running: 0,
            starts: VecDeque::new(),
        }
    }

    pub fn wait(&mut self, urgency: Urgency, one: T) {
        self.waiting[urgency as usize].push_back(one);
    }

    /// Whose turn it is. Those who are gone are left out.
    pub fn next(&mut self, now: Instant, is_gone: impl Fn(&T) -> bool) -> Turn<T> {
        for lane in &mut self.waiting {
            while lane.front().is_some_and(&is_gone) {
                lane.pop_front();
            }
        }
        let lane = self.waiting.iter_mut().find(|lane| !lane.is_empty());
        let Some(lane) = lane.filter(|_| self.running < self.limits.at_once.get()) else {
            return Turn::Nobody;
        };
        while self
            .starts
            .front()
            .is_some_and(|start| *start + SECOND <= now)
        {
            self.starts.pop_front();
        }
        let too_many = self.starts.len().checked_sub(self.limits.per_second.get());
        if let Some(start) = too_many.and_then(|at| self.starts.get(at)) {
            return Turn::Later(*start + SECOND);
        }
        let Some(one) = lane.pop_front() else {
            return Turn::Nobody;
        };
        self.running += 1;
        self.starts.push_back(now);
        Turn::Of(one)
    }

    pub fn ended(&mut self) {
        self.running = self.running.saturating_sub(1);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn turns(at_once: usize, per_second: usize) -> Turns<&'static str> {
        let [at_once, per_second] = [at_once, per_second].map(|it| NonZeroUsize::new(it).unwrap());
        Turns::new(Limits {
            at_once,
            per_second,
        })
    }

    #[test]
    fn the_urgent_ones_go_first_and_only_so_many_at_once() {
        let mut turns = turns(2, 10);
        let now = Instant::now();
        for (urgency, one) in [
            (Urgency::Background, "fetch"),
            (Urgency::Normal, "gone"),
            (Urgency::Normal, "diff"),
            (Urgency::High, "worktree"),
        ] {
            turns.wait(urgency, one);
        }
        let next = |turns: &mut Turns<_>| turns.next(now, |one| *one == "gone");
        assert_eq!(next(&mut turns), Turn::Of("worktree"));
        assert_eq!(next(&mut turns), Turn::Of("diff"));
        assert_eq!(next(&mut turns), Turn::Nobody, "no room");
        turns.ended();
        assert_eq!(next(&mut turns), Turn::Of("fetch"));
        turns.ended();
        assert_eq!(next(&mut turns), Turn::Nobody);
    }

    #[test]
    fn no_second_has_too_many_starts() {
        let mut turns = turns(100, 2);
        let begin = Instant::now();
        let at = |millis| begin + Duration::from_millis(millis);
        for _ in 0..5 {
            turns.wait(Urgency::Normal, "one");
        }
        for (now, expected) in [
            (0, Turn::Of("one")),
            (600, Turn::Of("one")),
            (700, Turn::Later(at(1000))),
            (1000, Turn::Of("one")),
            (1100, Turn::Later(at(1600))),
        ] {
            assert_eq!(turns.next(at(now), |_| false), expected, "{now}");
        }
        turns.wait(Urgency::High, "urgent");
        assert_eq!(turns.next(at(1600), |_| false), Turn::Of("urgent"));
        turns.limits.per_second = NonZeroUsize::MIN;
        assert_eq!(turns.next(at(1700), |_| false), Turn::Later(at(2600)));
    }
}
