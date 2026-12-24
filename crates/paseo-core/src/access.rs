//! Who may connect: the first message of a connection, and the pace of password attempts.

use std::time::{Duration, Instant};

pub const PROTOCOL_VERSION: i64 = 1;

/// Why a connection was refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Refusal {
    IncompatibleProtocol,
    PasswordRequired,
    IncorrectPassword,
    /// Too many checks are waiting already.
    Throttled,
}

/// How a client says who it is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Credential {
    Password(String),
    /// A kind the daemon no longer accepts over the network.
    Other,
}

/// What to do with a client's first message.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Admission {
    Admit,
    Refuse(Refusal),
    /// The answer depends on this password being right.
    CheckPassword(String),
}

pub fn admit(protocol: i64, credential: Option<Credential>, password_set: bool) -> Admission {
    if protocol < PROTOCOL_VERSION {
        return Admission::Refuse(Refusal::IncompatibleProtocol);
    }
    if !password_set {
        return Admission::Admit;
    }
    match credential {
        None => Admission::Refuse(Refusal::PasswordRequired),
        Some(Credential::Other) => Admission::Refuse(Refusal::IncorrectPassword),
        Some(Credential::Password(password)) => Admission::CheckPassword(password),
    }
}

/// Slows down password checks after several wrong ones in a row. There is no lockout.
#[derive(Debug, Default)]
pub struct AttemptPace {
    failures: u32,
    last_failure: Option<Instant>,
    next_slot: Option<Instant>,
}

impl AttemptPace {
    const FREE_FAILURES: u32 = 3;
    const FIRST_WAIT: Duration = Duration::from_millis(500);
    const LONGEST_WAIT: Duration = Duration::from_secs(5);
    const FORGET_AFTER: Duration = Duration::from_secs(60);

    /// How long the next check has to wait. Asking takes the slot, so checks that arrive together
    /// are spaced out.
    pub fn reserve(&mut self, now: Instant) -> Duration {
        if self.is_old(now) {
            *self = Self::default();
        }
        let Some(slot) = self.next_slot.filter(|slot| *slot > now) else {
            return Duration::ZERO;
        };
        self.next_slot = Some(slot + self.wait());
        slot - now
    }

    pub fn succeeded(&mut self) {
        *self = Self::default();
    }

    pub fn failed(&mut self, now: Instant) {
        if self.is_old(now) {
            self.failures = 0;
        }
        self.failures += 1;
        self.last_failure = Some(now);
        let wait = self.wait();
        if !wait.is_zero() {
            let slot = now + wait;
            self.next_slot = Some(self.next_slot.map_or(slot, |earlier| earlier.max(slot)));
        }
    }

    fn is_old(&self, now: Instant) -> bool {
        self.last_failure
            .is_some_and(|last| now.duration_since(last) >= Self::FORGET_AFTER)
    }

    fn wait(&self) -> Duration {
        let Some(doublings) = self.failures.checked_sub(Self::FREE_FAILURES + 1) else {
            return Duration::ZERO;
        };
        // Four doublings already pass the limit, so the shift cannot overflow.
        (Self::FIRST_WAIT * (1 << doublings.min(4))).min(Self::LONGEST_WAIT)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_password_is_only_asked_for_when_one_is_set() {
        let password = || Some(Credential::Password("p".into()));
        assert_eq!(admit(1, None, false), Admission::Admit);
        assert_eq!(admit(1, password(), false), Admission::Admit);
        assert_eq!(
            admit(1, None, true),
            Admission::Refuse(Refusal::PasswordRequired)
        );
        assert_eq!(
            admit(1, Some(Credential::Other), true),
            Admission::Refuse(Refusal::IncorrectPassword)
        );
        assert_eq!(
            admit(1, password(), true),
            Admission::CheckPassword("p".into())
        );
        assert_eq!(
            admit(0, password(), true),
            Admission::Refuse(Refusal::IncompatibleProtocol)
        );
    }

    #[test]
    fn waits_double_after_three_free_failures_and_stop_growing() {
        let mut now = Instant::now();
        let mut pace = AttemptPace::default();
        let mut waits = Vec::new();
        for _ in 0..9 {
            let wait = pace.reserve(now);
            waits.push(wait.as_millis());
            now += wait;
            pace.failed(now);
        }
        assert_eq!(waits, [0, 0, 0, 0, 500, 1000, 2000, 4000, 5000]);
    }

    #[test]
    fn checks_that_arrive_together_are_spaced_out() {
        let now = Instant::now();
        let mut pace = AttemptPace::default();
        for _ in 0..4 {
            pace.failed(now);
        }
        let waits = [(); 3].map(|()| pace.reserve(now).as_millis());
        assert_eq!(waits, [500, 1000, 1500]);
    }

    #[test]
    fn a_right_password_or_a_quiet_minute_ends_the_waiting() {
        let now = Instant::now();
        let mut pace = AttemptPace::default();
        for _ in 0..5 {
            pace.failed(now);
        }
        assert!(pace.reserve(now + Duration::from_secs(60)).is_zero());
        for _ in 0..5 {
            pace.failed(now);
        }
        pace.succeeded();
        assert!(pace.reserve(now).is_zero());
    }
}
