//! When to ask a remote for news without anybody asking, and what its answer means.

use std::time::Duration;

/// The time between two fetches.
const REST: Duration = Duration::from_secs(3 * 60);
/// The longest time after fetches that failed.
const LONGEST_REST: Duration = Duration::from_secs(60 * 60);

/// The fetches from the `origin` of one repository, one after another.
#[derive(Debug)]
pub struct Fetching {
    /// The address of the remote. Without one there is nothing to fetch.
    remote: Option<String>,
    stage: Stage,
}

#[derive(Debug)]
enum Stage {
    Due {
        /// How many fetches in a row failed before.
        failed: u32,
    },
    Running {
        failed: u32,
        again: Again,
    },
    Resting {
        failed: u32,
    },
    /// The remote wants a password or a key. Trying again by itself would not help.
    Refused,
}

/// Whether to fetch right after the fetch that is running.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Again {
    No,
    IfItFails,
    Always,
}

/// How a fetch ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Fetched {
    Done,
    Failed,
    Refused,
}

impl Fetched {
    /// `said` is the error, if there was one.
    pub fn of(said: Option<&str>) -> Self {
        match said {
            None => Self::Done,
            Some(said) if is_refusal(said) => Self::Refused,
            Some(_) => Self::Failed,
        }
    }
}

/// What to do next.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Next {
    Fetch,
    /// Fetch after this time since the last fetch ended.
    Rest(Duration),
    /// Nothing, until something changes.
    Wait,
}

impl Fetching {
    /// A repository that has this remote.
    pub fn new(remote: Option<&str>) -> Self {
        Self {
            remote: remote.map(str::to_owned),
            stage: Stage::Due { failed: 0 },
        }
    }

    pub fn next(&self) -> Next {
        match self.stage {
            _ if self.remote.is_none() => Next::Wait,
            Stage::Due { .. } => Next::Fetch,
            Stage::Resting { failed } => Next::Rest(rest(failed)),
            Stage::Running { .. } | Stage::Refused => Next::Wait,
        }
    }

    /// A checkout has another remote than before.
    pub fn moved(&mut self, remote: Option<&str>) {
        if self.remote.as_deref() == remote {
            return;
        }
        self.remote = remote.map(str::to_owned);
        self.stage = match &self.stage {
            Stage::Running { .. } => Stage::Running {
                failed: 0,
                again: match remote {
                    Some(_) => Again::Always,
                    None => Again::No,
                },
            },
            _ => Stage::Due { failed: 0 },
        };
    }

    /// Somebody did something with the repository, so what failed before may work now.
    pub fn may_work_now(&mut self) {
        match &mut self.stage {
            Stage::Running { failed, again } => {
                *failed = 0;
                if *again == Again::No {
                    *again = Again::IfItFails;
                }
            }
            Stage::Refused | Stage::Resting { failed: 1.. } => {
                self.stage = Stage::Due { failed: 0 };
            }
            Stage::Due { .. } | Stage::Resting { failed: 0 } => {}
        }
    }

    /// The time to rest is over.
    pub fn rested(&mut self) {
        if let Stage::Resting { failed } = self.stage {
            self.stage = Stage::Due { failed };
        }
    }

    pub fn began(&mut self) {
        let failed = match self.stage {
            Stage::Due { failed } => failed,
            _ => 0,
        };
        self.stage = Stage::Running {
            failed,
            again: Again::No,
        };
    }

    pub fn ended(&mut self, how: Fetched) {
        let Stage::Running { failed, again } = self.stage else {
            return;
        };
        let is_due = match again {
            Again::No => false,
            Again::IfItFails => how != Fetched::Done,
            Again::Always => true,
        };
        self.stage = match how {
            _ if is_due => Stage::Due { failed: 0 },
            Fetched::Done => Stage::Resting { failed: 0 },
            Fetched::Failed => Stage::Resting {
                failed: failed.saturating_add(1),
            },
            Fetched::Refused => Stage::Refused,
        };
    }
}

fn rest(failed: u32) -> Duration {
    (REST * 2_u32.pow(failed.min(5))).min(LONGEST_REST)
}

/// What Git says if nothing helps until the user does something, such as signing in.
const REFUSALS: [&str; 20] = [
    "terminal prompts disabled",
    "could not read username",
    "could not read password",
    "authentication failed",
    "invalid username or password",
    "invalid username or token",
    "invalid credentials",
    "bad credentials",
    "logon failed",
    "access denied",
    "permission denied",
    "host key verification failed",
    "too many authentication failures",
    "agent refused operation",
    "returned error: 401",
    "returned error: 403",
    "http 401",
    "http 403",
    "401 unauthorized",
    "403 forbidden",
];

fn is_refusal(said: &str) -> bool {
    let said = said.to_ascii_lowercase();
    REFUSALS.iter().any(|words| has_words(&said, words))
}

/// Whether these words are in a text, and not only as a part of longer ones.
fn has_words(text: &str, words: &str) -> bool {
    let is_letter = |letter: char| letter.is_ascii_alphanumeric() || letter == '_';
    text.match_indices(words).any(|(at, _)| {
        !text[..at].ends_with(is_letter) && !text[at + words.len()..].starts_with(is_letter)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const MINUTE: Duration = Duration::from_secs(60);

    fn after(how: &[Fetched]) -> Fetching {
        let mut fetching = Fetching::new(Some("a"));
        for how in how {
            fetching.rested();
            fetching.began();
            fetching.ended(*how);
        }
        fetching
    }

    #[test]
    fn failures_make_the_rest_longer() {
        use Fetched::{Done, Failed};
        assert_eq!(after(&[]).next(), Next::Fetch);
        for (failures, minutes) in [(0, 3), (1, 6), (2, 12), (3, 24), (4, 48), (5, 60), (40, 60)] {
            let fetching = after(&vec![Failed; failures]);
            let expected = match failures {
                0 => Next::Fetch,
                _ => Next::Rest(minutes * MINUTE),
            };
            assert_eq!(fetching.next(), expected, "{failures}");
        }
        assert_eq!(
            after(&[Failed, Failed, Done]).next(),
            Next::Rest(3 * MINUTE)
        );
    }

    #[test]
    fn a_refusal_waits_until_somebody_does_something() {
        let mut fetching = after(&[Fetched::Refused]);
        assert_eq!(fetching.next(), Next::Wait);
        fetching.may_work_now();
        assert_eq!(fetching.next(), Next::Fetch);
        let mut fetching = after(&[Fetched::Done]);
        fetching.may_work_now();
        assert_eq!(
            fetching.next(),
            Next::Rest(3 * MINUTE),
            "nothing had failed"
        );
    }

    #[test]
    fn a_running_fetch_is_repeated_only_if_that_helps() {
        for (how, expected) in [
            (Fetched::Done, Next::Rest(3 * MINUTE)),
            (Fetched::Failed, Next::Fetch),
            (Fetched::Refused, Next::Fetch),
        ] {
            let mut fetching = after(&[]);
            fetching.began();
            fetching.may_work_now();
            assert_eq!(fetching.next(), Next::Wait);
            fetching.ended(how);
            assert_eq!(fetching.next(), expected);
        }
    }

    #[test]
    fn another_remote_is_fetched_at_once() {
        let mut fetching = after(&[Fetched::Done]);
        fetching.moved(Some("a"));
        assert_eq!(fetching.next(), Next::Rest(3 * MINUTE), "it is the same");
        fetching.moved(None);
        assert_eq!(fetching.next(), Next::Wait);
        fetching.moved(Some("b"));
        fetching.rested();
        assert_eq!(fetching.next(), Next::Fetch);
        fetching.began();
        fetching.moved(Some("c"));
        fetching.ended(Fetched::Done);
        assert_eq!(fetching.next(), Next::Fetch);
        fetching.began();
        fetching.moved(None);
        fetching.ended(Fetched::Failed);
        assert_eq!(fetching.next(), Next::Wait);
        assert_eq!(Fetching::new(None).next(), Next::Wait);
    }

    #[test]
    fn knows_a_refusal() {
        for (said, expected) in [
            (
                "fatal: Authentication failed for 'https://example.com/a'",
                Fetched::Refused,
            ),
            ("The requested URL returned error: 403", Fetched::Refused),
            (
                "git@example.com: Permission denied (publickey).",
                Fetched::Refused,
            ),
            (
                "could not read Username for 'https://example.com'",
                Fetched::Refused,
            ),
            ("The requested URL returned error: 4031", Fetched::Failed),
            ("The requested URL returned error: 500", Fetched::Failed),
            ("Could not resolve host: example.com", Fetched::Failed),
        ] {
            assert_eq!(Fetched::of(Some(said)), expected, "{said}");
        }
        assert_eq!(Fetched::of(None), Fetched::Done);
    }
}
