//! When to ask a code host again about a pull request that somebody follows.

use std::time::Duration;

/// While its checks run.
const SOON: Duration = Duration::from_secs(20);
const USUAL: Duration = Duration::from_secs(120);
/// The longest wait after failures.
const LONGEST: Duration = Duration::from_secs(300);
/// Looks fall on multiples of this, so that one question can be about many pull requests.
const STEP: Duration = Duration::from_secs(5);

/// The regular looks at one pull request. All times are since the same start.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Looks {
    /// `None` while somebody looks, or if there is no need to.
    due: Option<Duration>,
    /// How many looks failed since the last good one.
    failures: u32,
    checks_run: bool,
}

/// What came out of a look.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Outcome {
    Seen { checks_run: bool },
    Failed,
}

impl Looks {
    /// The first look is right away.
    pub fn new(now: Duration) -> Self {
        Self {
            due: Some(now),
            failures: 0,
            checks_run: false,
        }
    }

    pub fn due(&self) -> Option<Duration> {
        self.due
    }

    pub fn begin(&mut self) {
        self.due = None;
    }

    /// Plans the next look. It counts from when this one began, so that a slow host does not move it away from the
    /// others.
    pub fn end(&mut self, began: Duration, now: Duration, outcome: Outcome) {
        match outcome {
            Outcome::Seen { checks_run } => {
                self.checks_run = checks_run;
                self.failures = 0;
            }
            Outcome::Failed => self.failures += 1,
        }
        let next = aligned(began + self.wait());
        self.due = Some(match next >= now {
            true => next,
            false => aligned(now + self.wait()),
        });
    }

    /// One failure alone changes nothing.
    fn wait(&self) -> Duration {
        let usual = if self.checks_run { SOON } else { USUAL };
        let doublings = self.failures.saturating_sub(1).min(8);
        match doublings {
            0 => usual,
            _ => (usual * 2_u32.pow(doublings)).min(LONGEST),
        }
    }
}

fn aligned(at: Duration) -> Duration {
    let steps = at.as_millis().div_ceil(STEP.as_millis());
    STEP * u32::try_from(steps).unwrap_or(u32::MAX)
}

/// How many more questions a host answers before its next reset.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Budget {
    pub limit: u64,
    pub remaining: u64,
}

impl Budget {
    /// The rest is for what the user asks, here and in other programs.
    pub fn is_low(self) -> bool {
        self.remaining * 10 <= self.limit * 4
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const fn s(seconds: u64) -> Duration {
        Duration::from_secs(seconds)
    }

    #[test]
    fn running_checks_are_looked_at_more_often() {
        let mut looks = Looks::new(s(1));
        assert_eq!(looks.due(), Some(s(1)));
        looks.begin();
        assert_eq!(looks.due(), None);
        looks.end(s(1), s(2), Outcome::Seen { checks_run: true });
        assert_eq!(looks.due(), Some(s(25)));
        looks.end(s(25), s(26), Outcome::Seen { checks_run: false });
        assert_eq!(looks.due(), Some(s(145)));
    }

    #[test]
    fn a_look_that_took_too_long_does_not_make_the_next_one_late() {
        let mut looks = Looks::new(s(0));
        looks.end(s(0), s(31), Outcome::Seen { checks_run: true });
        assert_eq!(looks.due(), Some(s(55)));
    }

    #[test]
    fn after_more_than_one_failure_the_waits_get_longer() {
        let mut looks = Looks::new(s(0));
        looks.end(s(0), s(0), Outcome::Seen { checks_run: true });
        let waits = [20, 40, 80, 160, 300, 300].map(s);
        for wait in waits {
            looks.end(s(0), s(0), Outcome::Failed);
            assert_eq!(looks.due(), Some(wait));
        }
        looks.end(s(0), s(0), Outcome::Seen { checks_run: true });
        assert_eq!(looks.due(), Some(s(20)));
    }

    #[test]
    fn a_part_of_the_budget_is_left_for_others() {
        let left = |remaining| Budget {
            limit: 5_000,
            remaining,
        };
        assert!(left(2_000).is_low());
        assert!(!left(2_001).is_low());
    }
}
