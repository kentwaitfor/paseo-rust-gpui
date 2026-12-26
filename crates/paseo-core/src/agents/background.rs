//! Work that goes on after the turn that began it: the provider's, and what the daemon does for the agent.

use super::Agent;

/// Something that the agent waits for, such as a command in the background.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Work {
    pub id: String,
    /// The provider's word for it, such as `shell`.
    pub kind: String,
    pub description: Option<String>,
    pub command: Option<String>,
    /// Whether the provider can stop it alone.
    pub can_stop: bool,
}

/// Work that goes on, and since when.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Going {
    pub work: Work,
    pub since: String,
    /// What a client shows to stop it, so that it cannot stop another one by mistake. `None` if
    /// this cannot be stopped.
    pub stop: Option<String>,
}

/// The ids of the daemon's own work begin with these.
const DAEMON: [&str; 2] = ["heartbeat:", "daemon:"];
/// A provider's id gets this in front if it could be taken for one of the daemon's.
const PROVIDER: &str = "provider:";
const WATCH: &str = "daemon:change-request-watch:";

/// The daemon looks at a pull request for the agent.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Watch {
    pub url: String,
    pub description: String,
    pub since: String,
    /// What a client shows to stop it.
    pub token: String,
}

impl Watch {
    /// The pull request of the work with this id, if it is one of these.
    pub fn url_in(id: &str) -> Option<&str> {
        id.strip_prefix(WATCH)
    }
}

impl From<Watch> for Going {
    fn from(watch: Watch) -> Self {
        Self {
            work: Work {
                id: format!("{WATCH}{}", watch.url),
                kind: "monitor".into(),
                description: Some(watch.description),
                command: None,
                can_stop: true,
            },
            since: watch.since,
            stop: Some(watch.token),
        }
    }
}

/// Whether this is the id of work that the daemon does itself.
pub fn is_the_daemons(id: &str) -> bool {
    DAEMON.iter().any(|start| id.starts_with(start))
}

fn shown_id(id: String) -> String {
    match is_the_daemons(&id) || id.starts_with(PROVIDER) {
        true => format!("{PROVIDER}{id}"),
        false => id,
    }
}

impl Agent {
    /// The provider's work first. `None` if nobody ever said anything about it.
    pub fn background(&self) -> Option<Vec<&Going>> {
        let has_any = self.background.is_some() || !self.errands.is_empty();
        has_any.then(|| {
            let own = self.background.iter().flatten();
            own.chain(&self.errands).collect()
        })
    }

    /// Takes over everything that the daemon does for the agent. `false` if it is the same as before.
    pub fn has_errands(&mut self, all: Vec<Going>) -> bool {
        std::mem::replace(&mut self.errands, all) != self.errands
    }

    /// Takes over the provider's whole list. `false` if it is the same as before.
    /// `token` makes a new secret for each thing that can be stopped.
    pub fn works_on(&mut self, all: Vec<Work>, now: &str, token: impl Fn() -> String) -> bool {
        let before = self.background.take();
        let mut list: Vec<Going> = vec![];
        for mut work in all {
            work.id = shown_id(work.id);
            if list.iter().any(|known| known.work.id == work.id) {
                continue;
            }
            let mut earlier = before.iter().flatten();
            let earlier = earlier.find(|known| known.work.id == work.id);
            let since = earlier.map_or(now, |known| &known.since).to_owned();
            let stop = earlier.and_then(|known| known.stop.clone());
            let stop = work.can_stop.then(|| stop.unwrap_or_else(&token));
            list.push(Going { work, since, stop });
        }
        self.background = Some(list);
        self.background != before
    }

    /// The provider's own id of work that a client may stop now.
    pub fn may_stop<'a>(&self, id: &'a str, token: &str) -> Option<&'a str> {
        let mut all = self.background.iter().flatten();
        let may = all.any(|going| going.work.id == id && going.stop.as_deref() == Some(token));
        may.then(|| id.strip_prefix(PROVIDER).unwrap_or(id))
    }

    /// Forgets the provider's list, because it no longer runs. `false` if there was none.
    pub fn stops_background(&mut self) -> bool {
        self.background.take().is_some()
    }

    /// Sets how many other agents this one follows until they finish. `false` if it is the same
    /// as before.
    pub fn awaits(&mut self, others: usize) -> bool {
        std::mem::replace(&mut self.awaited, others) != others
    }

    /// Whether it follows another agent that has not finished.
    pub fn awaits_others(&self) -> bool {
        self.awaited > 0
    }

    /// Whether the provider's program has to go on for what the agent waits for. The daemon's own work goes on without it.
    pub fn needs_its_program(&self) -> bool {
        self.background.as_ref().is_some_and(|all| !all.is_empty()) || self.awaits_others()
    }

    /// How many things the agent waits for: work in the background, and other agents.
    pub fn waits_for(&self) -> usize {
        self.background.as_ref().map_or(0, Vec::len) + self.errands.len() + self.awaited
    }
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;

    use super::super::{Plan, Session, Standing};
    use super::*;

    #[test]
    fn an_agent_waits_for_what_goes_on_after_its_turn() {
        let work = |id: &str| Work {
            id: id.into(),
            kind: "shell".into(),
            description: None,
            command: None,
            can_stop: false,
        };
        let mut agent = Agent::new(Plan::default(), Session::default(), "1");
        agent.ready("1");
        assert_eq!(agent.background(), None);
        assert!(agent.works_on(vec![work("a"), work("a")], "2", String::new));
        assert_eq!(
            (agent.waits_for(), agent.standing()),
            (1, Standing::Waiting)
        );
        assert!(!agent.works_on(vec![work("a")], "3", String::new));
        assert!(agent.works_on(vec![work("b"), work("a")], "4", String::new));
        let since = agent.background().unwrap_or_default();
        assert_eq!((&*since[0].since, &*since[1].since), ("4", "2"));

        agent.start("t".into(), "5").unwrap();
        assert_eq!(agent.standing(), Standing::Running);
        assert!(agent.works_on(vec![], "6", String::new));
        assert_eq!((agent.waits_for(), agent.background()), (0, Some(vec![])));
        assert!(agent.stops_background());
        assert!(!agent.stops_background());
    }

    #[test]
    fn only_the_token_of_running_work_stops_it() {
        let work = |id: &str, can_stop| Work {
            id: id.into(),
            kind: "shell".into(),
            description: None,
            command: None,
            can_stop,
        };
        let made = Cell::new(0);
        let token = || {
            made.set(made.get() + 1);
            format!("token {}", made.get())
        };
        let mut agent = Agent::new(Plan::default(), Session::default(), "1");
        agent.works_on(vec![work("a", true), work("b", false)], "1", token);
        assert_eq!(agent.may_stop("a", "token 1"), Some("a"));
        assert_eq!(agent.may_stop("a", "token 2"), None);
        assert_eq!(agent.may_stop("b", ""), None);
        // It keeps its token as long as it runs, and gets another one if it runs again.
        agent.works_on(vec![work("a", true), work("c", true)], "2", token);
        assert_eq!(agent.may_stop("a", "token 1"), Some("a"));
        assert_eq!(agent.may_stop("c", "token 2"), Some("c"));
        assert_eq!(agent.may_stop("c", "token 1"), None);
        agent.works_on(vec![], "3", token);
        assert_eq!(agent.may_stop("a", "token 1"), None);
        agent.works_on(vec![work("a", true)], "4", token);
        assert_eq!(agent.may_stop("a", "token 1"), None);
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

    #[test]
    fn what_the_daemon_does_for_an_agent_outlives_the_provider() {
        let work = |id: &str| Work {
            id: id.into(),
            kind: "shell".into(),
            description: None,
            command: None,
            can_stop: true,
        };
        let watch = Watch {
            url: "https://github.com/a/b/pull/1".into(),
            description: "a/b #1".into(),
            since: "1".into(),
            token: "secret".into(),
        };
        let mut agent = Agent::new(Plan::default(), Session::default(), "1");
        agent.ready("1");
        assert!(agent.has_errands(vec![watch.clone().into()]));
        assert!(!agent.has_errands(vec![watch.into()]));
        assert_eq!((agent.waits_for(), agent.needs_its_program()), (1, false));
        let ids = |agent: &Agent| {
            let all = agent.background().unwrap().into_iter();
            all.map(|going| going.work.id.clone()).collect::<Vec<_>>()
        };
        let own = "daemon:change-request-watch:https://github.com/a/b/pull/1";
        // A provider cannot pass its work off as the daemon's.
        agent.works_on(vec![work(own), work("a")], "2", || "token".into());
        let escaped = format!("provider:{own}");
        assert_eq!(ids(&agent), [&*escaped, "a", own]);
        assert_eq!(agent.may_stop(&escaped, "token"), Some(own));
        assert_eq!(agent.may_stop(own, "secret"), None);
        assert_eq!(Watch::url_in(own), Some("https://github.com/a/b/pull/1"));
        assert_eq!(Watch::url_in(&escaped), None);

        agent.close();
        assert_eq!((ids(&agent), agent.waits_for()), (vec![own.into()], 1));
        assert!(agent.has_errands(vec![]));
        assert_eq!((agent.background(), agent.waits_for()), (None, 0));
    }
}
