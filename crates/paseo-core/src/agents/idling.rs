//! Which agents did nothing for so long that their programs can stop. The next message starts them
//! again.

use std::collections::HashMap;
use std::time::Duration;

/// How long an agent keeps its program without a use for it.
pub const LIMIT: Duration = Duration::from_hours(1);

/// An open conversation, and what counts for how long it goes on.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Open {
    pub agent: String,
    /// Another one each time the conversation is opened.
    pub conversation: u64,
    /// The agent that this one works for.
    pub parent: Option<String>,
    /// The provider can open the conversation again.
    pub can_return: bool,
    /// When the agent changed last, as a time since the epoch.
    pub changed_at: Duration,
    /// Nothing goes on, and nobody waits for anything.
    pub is_free: bool,
}

/// An agent, and all that work for it, also through others.
pub fn family<'a>(root: &'a Open, all: &'a [Open]) -> Vec<&'a Open> {
    let mut family = vec![root];
    let mut at = 0;
    while let Some(parent) = family.get(at).map(|parent| &parent.agent) {
        let is_new =
            |family: &[&Open], child: &Open| family.iter().all(|known| known.agent != child.agent);
        for child in all {
            if child.parent.as_ref() == Some(parent) && is_new(&family, child) {
                family.push(child);
            }
        }
        at += 1;
    }
    family
}

/// Since when conversations have no use.
#[derive(Debug, Default)]
pub struct Clocks(HashMap<u64, Clock>);

#[derive(Debug, Clone, Copy)]
struct Clock {
    since: Duration,
    /// Something needed the conversation the last time.
    is_held: bool,
}

impl Clocks {
    /// Begins to count for new conversations, and forgets those that are over.
    pub fn follow(&mut self, all: &[Open], now: Duration) {
        self.0
            .retain(|id, _| all.iter().any(|open| open.conversation == *id));
        for open in all {
            self.0.entry(open.conversation).or_insert(Clock {
                since: now,
                is_held: false,
            });
        }
    }

    /// Something needs the conversation, so its time begins again.
    pub fn hold(&mut self, open: &Open, now: Duration) {
        let clock = Clock {
            since: now,
            is_held: true,
        };
        self.0.insert(open.conversation, clock);
    }

    /// Nothing needs the conversation now. `true` if that is so for long enough.
    pub fn is_due(&mut self, open: &Open, now: Duration) -> bool {
        let clock = self.0.entry(open.conversation).or_insert(Clock {
            since: now,
            is_held: false,
        });
        if clock.is_held {
            *clock = Clock {
                since: now,
                is_held: false,
            };
        }
        now.saturating_sub(clock.since.max(open.changed_at)) >= LIMIT
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn minutes(count: u64) -> Duration {
        Duration::from_mins(count)
    }

    fn open(agent: &str, conversation: u64, parent: Option<&str>) -> Open {
        Open {
            agent: agent.into(),
            conversation,
            parent: parent.map(str::to_owned),
            can_return: true,
            changed_at: Duration::ZERO,
            is_free: true,
        }
    }

    #[test]
    fn a_family_ends_even_if_agents_work_for_each_other() {
        let all = [
            open("a", 1, Some("c")),
            open("b", 2, Some("a")),
            open("c", 3, Some("b")),
            open("d", 4, None),
        ];
        let names = |root: &Open| -> Vec<_> {
            let family = family(root, &all).into_iter();
            family.map(|open| open.agent.clone()).collect()
        };
        assert_eq!(names(&all[0]), ["a", "b", "c"]);
        assert_eq!(names(&all[3]), ["d"]);
    }

    #[test]
    fn the_hour_begins_with_the_last_change_or_use() {
        let mut agent = open("a", 1, None);
        let mut clocks = Clocks::default();
        clocks.follow(std::slice::from_ref(&agent), minutes(0));
        assert!(!clocks.is_due(&agent, minutes(59)));
        assert!(clocks.is_due(&agent, minutes(60)));

        agent.changed_at = minutes(59);
        assert!(!clocks.is_due(&agent, minutes(118)));
        assert!(clocks.is_due(&agent, minutes(119)));

        // It counts from the first look after the use.
        clocks.hold(&agent, minutes(119));
        assert!(!clocks.is_due(&agent, minutes(125)));
        assert!(!clocks.is_due(&agent, minutes(184)));
        assert!(clocks.is_due(&agent, minutes(185)));

        // The same agent with another conversation is new.
        agent.conversation = 2;
        clocks.follow(std::slice::from_ref(&agent), minutes(200));
        assert!(!clocks.is_due(&agent, minutes(259)));
        assert!(clocks.is_due(&agent, minutes(260)));
    }
}
