//! Which hosts asked us to wait, for the regular looks at the pull requests on them.

use std::collections::HashMap;
use std::sync::{Mutex, MutexGuard, PoisonError};

use jiff::Timestamp;

use crate::code_hosts::{Failure, Pace, Pause};

/// How many pull requests on a host are looked at side by side.
const AT_ONCE: usize = 2;

#[derive(Debug, Clone, Copy)]
struct Wait {
    /// Until then, no look begins.
    looks: Timestamp,
    /// The host refused a question, so until then there are none at all. This stays afterwards, until a look gets through.
    questions: Option<Timestamp>,
}

#[derive(Default)]
pub struct Patience(Mutex<HashMap<String, Wait>>);

impl Patience {
    /// The host still answers, but no new look should begin before this.
    pub fn slow_down(&self, host: &str, until: Timestamp) {
        drop(self.wait(host, until));
    }

    /// The host refused a question.
    pub fn stop(&self, host: &str, until: Timestamp) -> Failure {
        let mut waits = self.wait(host, until);
        if let Some(wait) = waits.get_mut(host) {
            wait.questions = wait.questions.max(Some(until));
        }
        busy(host, until)
    }

    /// Fails while the host refuses questions.
    pub fn check(&self, host: &str) -> Result<(), Failure> {
        let until = self.waits().get(host).and_then(|wait| wait.questions);
        match until.filter(|until| *until > Timestamp::now()) {
            Some(until) => Err(busy(host, until)),
            None => Ok(()),
        }
    }

    pub fn pause(&self, host: &str) -> Option<Pause> {
        let until = self.waits().get(host)?.looks;
        (until > Timestamp::now()).then(|| Pause {
            until,
            why: busy(host, until).to_string(),
        })
    }

    /// After a refusal, one look goes alone, so that no other one takes what the host allows.
    pub fn pace(&self, host: &str) -> Pace {
        let waits = self.waits();
        let was_refused = waits.get(host).is_some_and(|wait| wait.questions.is_some());
        Pace::Apart(if was_refused { 1 } else { AT_ONCE })
    }

    /// A look got through.
    pub fn got_through(&self, host: &str) {
        let now = Timestamp::now();
        let mut waits = self.waits();
        if let Some(wait) = waits.get_mut(host) {
            wait.questions = wait.questions.filter(|until| *until > now);
            if wait.questions.is_none() && wait.looks <= now {
                waits.remove(host);
            }
        }
    }

    fn wait(&self, host: &str, until: Timestamp) -> MutexGuard<'_, HashMap<String, Wait>> {
        let mut waits = self.waits();
        let wait = waits.entry(host.to_owned()).or_insert(Wait {
            looks: until,
            questions: None,
        });
        wait.looks = until.max(wait.looks);
        waits
    }

    fn waits(&self) -> MutexGuard<'_, HashMap<String, Wait>> {
        // Every change is whole after each step, also if there is a panic.
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

fn busy(host: &str, until: Timestamp) -> Failure {
    Failure::Busy {
        host: host.to_owned(),
        until,
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;

    const HOST: &str = "git.example.com";

    fn in_seconds(seconds: i64) -> Timestamp {
        Timestamp::now() + jiff::SignedDuration::from_secs(seconds)
    }

    #[test]
    fn a_host_that_still_answers_only_gets_no_new_looks() {
        let patience = Patience::default();
        let until = in_seconds(60);
        patience.slow_down(HOST, until);
        patience.slow_down(HOST, in_seconds(30));
        assert_eq!(patience.pause(HOST).map(|pause| pause.until), Some(until));
        assert!(patience.check(HOST).is_ok());
        assert_eq!(patience.pace(HOST), Pace::Apart(2));
        assert_eq!(patience.pause("other.example.com"), None);
    }

    #[test]
    fn after_a_refusal_one_look_goes_alone_until_it_gets_through() {
        let patience = Patience::default();
        let until = Timestamp::now() + Duration::from_millis(50);
        let why = patience.stop(HOST, until).to_string();
        let expected =
            format!("Change request polling for {HOST} is rate-limited until {until:.3}");
        assert_eq!(why, expected);
        assert_eq!(patience.pause(HOST).map(|pause| pause.why), Some(why));
        assert!(patience.check(HOST).is_err());
        // A look that began earlier does not end the wait.
        patience.got_through(HOST);
        assert_eq!(patience.pace(HOST), Pace::Apart(1));

        std::thread::sleep(Duration::from_millis(60));
        assert!(patience.check(HOST).is_ok());
        assert_eq!(patience.pause(HOST), None);
        assert_eq!(patience.pace(HOST), Pace::Apart(1));
        patience.got_through(HOST);
        assert_eq!(patience.pace(HOST), Pace::Apart(2));
    }
}
