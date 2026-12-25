//! What an agent's program in a terminal is doing, as its hooks report it.

use std::time::SystemTime;

use serde::{Deserialize, Serialize};

/// What a hook can report.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Reported {
    Working,
    Idle,
    /// The agent waits for an answer.
    Attention,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Attention {
    Finished,
    NeedsInput,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Working {
    Yes,
    /// With what the user has not seen yet.
    No(Option<Attention>),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Activity {
    pub working: Working,
    pub since: SystemTime,
}

/// A terminal without an agent has no activity, which is not the same as an idle agent.
#[derive(Debug, Default)]
pub struct Tracker(Option<Activity>);

impl Tracker {
    pub fn activity(&self) -> Option<Activity> {
        self.0
    }

    /// Each of these returns whether something changed.
    pub fn report(&mut self, reported: Reported) -> bool {
        let working = match (reported, self.working()) {
            (Reported::Working, _) => Working::Yes,
            (Reported::Attention, _) => Working::No(Some(Attention::NeedsInput)),
            // It stays unseen when the program says again that it is idle.
            (Reported::Idle, Some(Working::Yes | Working::No(Some(Attention::Finished)))) => {
                Working::No(Some(Attention::Finished))
            }
            (Reported::Idle, _) => Working::No(None),
        };
        self.set(Some(working))
    }

    /// The user has seen it.
    pub fn clear_attention(&mut self) -> bool {
        matches!(self.working(), Some(Working::No(Some(_)))) && self.set(Some(Working::No(None)))
    }

    /// The user stopped the agent, which then reports nothing more.
    pub fn interrupt(&mut self) -> bool {
        self.working() == Some(Working::Yes) && self.set(None)
    }

    fn working(&self) -> Option<Working> {
        self.0.map(|activity| activity.working)
    }

    fn set(&mut self, working: Option<Working>) -> bool {
        if self.working() == working {
            return false;
        }
        let since = SystemTime::now();
        self.0 = working.map(|working| Activity { working, since });
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_agent_that_ends_its_work_wants_to_be_seen_once() {
        let mut tracker = Tracker::default();
        assert!(!tracker.interrupt() && !tracker.clear_attention());
        assert!(tracker.report(Reported::Idle));
        assert_eq!(tracker.working(), Some(Working::No(None)));

        assert!(tracker.report(Reported::Working) && !tracker.report(Reported::Working));
        assert!(!tracker.clear_attention());
        assert!(tracker.report(Reported::Idle) && !tracker.report(Reported::Idle));
        let finished = Some(Working::No(Some(Attention::Finished)));
        assert_eq!(tracker.working(), finished);
        assert!(tracker.clear_attention() && !tracker.clear_attention());
        assert_eq!(tracker.working(), Some(Working::No(None)));
    }

    #[test]
    fn a_question_ends_when_the_agent_is_idle_or_works() {
        let mut tracker = Tracker::default();
        assert!(tracker.report(Reported::Attention));
        assert!(tracker.report(Reported::Idle));
        assert_eq!(tracker.working(), Some(Working::No(None)));
        assert!(tracker.report(Reported::Attention) && tracker.report(Reported::Working));
        assert!(tracker.interrupt());
        assert_eq!(tracker.activity(), None);
    }
}
