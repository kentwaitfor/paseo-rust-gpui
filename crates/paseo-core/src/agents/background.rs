//! Work that goes on after the turn that began it.

use super::Agent;

/// Something that the agent waits for, such as a command in the background.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Work {
    pub id: String,
    /// The provider's word for it, such as `shell`.
    pub kind: String,
    pub description: Option<String>,
    pub command: Option<String>,
}

/// Work that goes on, and since when.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Going {
    pub work: Work,
    pub since: String,
}

impl Agent {
    /// `None` if the provider never said anything about it.
    pub fn background(&self) -> Option<&[Going]> {
        self.background.as_deref()
    }

    /// Takes over the provider's whole list. `false` if it is the same as before.
    pub fn works_on(&mut self, all: Vec<Work>, now: &str) -> bool {
        let before = self.background.take();
        let mut list: Vec<Going> = vec![];
        for work in all {
            if list.iter().any(|known| known.work.id == work.id) {
                continue;
            }
            let mut earlier = before.iter().flatten();
            let earlier = earlier.find(|known| known.work.id == work.id);
            let since = earlier.map_or(now, |known| &known.since).to_owned();
            list.push(Going { work, since });
        }
        self.background = Some(list);
        self.background != before
    }

    /// Forgets the list, because the provider no longer runs. `false` if there was none.
    pub fn stops_background(&mut self) -> bool {
        self.background.take().is_some()
    }

    /// Sets how many other agents this one follows until they finish. `false` if it is the same
    /// as before.
    pub fn awaits(&mut self, others: usize) -> bool {
        std::mem::replace(&mut self.awaited, others) != others
    }

    /// How many things the agent waits for: its work in the background, and other agents.
    pub fn waits_for(&self) -> usize {
        self.background.as_ref().map_or(0, Vec::len) + self.awaited
    }
}

#[cfg(test)]
mod tests {
    use super::super::{Plan, Session, Standing};
    use super::*;

    #[test]
    fn an_agent_waits_for_what_goes_on_after_its_turn() {
        let work = |id: &str| Work {
            id: id.into(),
            kind: "shell".into(),
            description: None,
            command: None,
        };
        let mut agent = Agent::new(Plan::default(), Session::default(), "1");
        agent.ready("1");
        assert_eq!(agent.background(), None);
        assert!(agent.works_on(vec![work("a"), work("a")], "2"));
        assert_eq!(
            (agent.waits_for(), agent.standing()),
            (1, Standing::Waiting)
        );
        assert!(!agent.works_on(vec![work("a")], "3"));
        assert!(agent.works_on(vec![work("b"), work("a")], "4"));
        let since: Vec<_> = agent.background().unwrap_or_default().iter().collect();
        assert_eq!((&*since[0].since, &*since[1].since), ("4", "2"));

        agent.start("t".into(), "5").unwrap();
        assert_eq!(agent.standing(), Standing::Running);
        assert!(agent.works_on(vec![], "6"));
        assert_eq!((agent.waits_for(), agent.background()), (0, Some(&[][..])));
        assert!(agent.stops_background());
        assert!(!agent.stops_background());
    }

    #[test]
    fn an_agent_waits_for_the_agents_that_it_follows() {
        let mut agent = Agent::new(Plan::default(), Session::default(), "1");
        agent.ready("1");
        assert!(!agent.awaits(0));
        assert!(agent.awaits(2));
        assert!(!agent.awaits(2));
        assert_eq!(
            (agent.waits_for(), agent.background(), agent.standing()),
            (2, None, Standing::Waiting)
        );
        // What it follows is saved, so it stays when its provider stops.
        agent.close();
        assert_eq!(agent.waits_for(), 2);
        assert!(agent.awaits(0));
        assert_eq!(agent.standing(), Standing::Done);
    }
}
