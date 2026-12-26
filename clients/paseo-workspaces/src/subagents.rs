//! What an agent started: other agents of Paseo, and subagents inside of its provider.

use paseo_client::chat::Time;
use paseo_client::directory::{Agent, Turn};
use paseo_client::subagents::{Shown, Subagent};
use paseo_protocol::{AgentStatus, ProviderSubagentDescriptorPayloadStatus as Status};

use crate::activity::{parent_anywhere, parent_of};
use crate::key::{HostId, WorkspaceKey};
use crate::on_host::{AgentId, AgentKey};
use crate::state::State;
use crate::tabs::own_title;

/// Whose subagents are meant.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub enum Parent {
    Agent(String),
    /// A subagent of a provider, which only starts others of its kind.
    Subagent {
        agent: String,
        id: String,
    },
}

impl Parent {
    /// The agent itself, or the one that the subagent belongs to.
    pub fn agent(&self) -> &str {
        match self {
            Self::Agent(agent) | Self::Subagent { agent, .. } => agent,
        }
    }

    /// The ID of the subagent, if it is one.
    pub fn subagent(&self) -> Option<&str> {
        match self {
            Self::Agent(_) => None,
            Self::Subagent { id, .. } => Some(id),
        }
    }
}

/// With the ID from the daemon.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Child {
    /// It can be on another daemon than the one that started it.
    Agent(AgentKey),
    /// Its provider runs it. The ID only means something together with that of the agent.
    OfProvider(String),
}

impl Child {
    pub fn id(&self) -> &str {
        match self {
            Self::Agent(key) => key.id().as_str(),
            Self::OfProvider(id) => id,
        }
    }
}

/// One subagent in the list of its parent.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Row {
    pub child: Child,
    pub provider: String,
    /// `None` until it has a name of its own.
    pub label: Option<String>,
    /// What the provider says about it. An agent of Paseo has none here.
    pub subtitle: Option<String>,
    /// What it does, whether or not somebody looked at it since.
    pub state: State,
    /// It can be put away together with all others that are done.
    pub is_finished: bool,
    /// Where an agent works. An older daemon does not say.
    pub workspace: Option<String>,
    created_at: Option<Time>,
}

/// The oldest comes first. `agents` are those of all daemons, `host` has the parent, and `subagents`
/// are its own.
pub fn rows<'a>(
    parent: &Parent,
    host: &HostId,
    agents: impl Iterator<Item = (&'a HostId, &'a Agent)>,
    subagents: &Shown,
) -> Vec<Row> {
    let mut rows = match parent {
        Parent::Agent(id) => {
            let started = |(own, agent): &(&HostId, &Agent)| {
                is_listed(agent) && parent_anywhere(agent, own) == Some((&host.0, id))
            };
            let own = agents.filter(started);
            let own = own.map(|(own, agent)| Row::of_agent(own, agent));
            own.chain(subagents.started_by(id, None).map(Row::of_provider))
                .collect()
        }
        Parent::Subagent { agent, id } => {
            let own = subagents.started_by(agent, Some(id));
            own.map(Row::of_provider).collect::<Vec<_>>()
        }
    };
    rows.sort_by_key(|row| row.created_at);
    rows
}

fn is_listed(agent: &Agent) -> bool {
    let is_archived = agent.said.archived_at.iter().flatten().next().is_some();
    !is_archived && agent.said.background != Some(true)
}

impl Row {
    fn of_agent(host: &HostId, agent: &Agent) -> Self {
        let said = &agent.said;
        let work = said.background_work.as_ref();
        let is_at_rest = matches!(
            said.status,
            AgentStatus::Idle | AgentStatus::Error | AgentStatus::Closed
        );
        let waits_for_nothing =
            work.is_none_or(|work| work.count == 0) && said.waiting_on.unwrap_or(0) == 0;
        Self {
            child: Child::Agent(AgentKey::new(host.clone(), AgentId::new(&*said.id))),
            provider: said.provider.clone(),
            label: said.title.as_deref().and_then(own_title),
            subtitle: None,
            state: state_of(agent),
            is_finished: is_at_rest && waits_for_nothing,
            workspace: said.workspace_id.clone(),
            created_at: Time::parse(&said.created_at),
        }
    }

    pub(crate) fn of_provider(subagent: &Subagent) -> Self {
        let said = &subagent.said;
        // The title only says what kind it is, which others of its list share.
        let task = said.description.as_deref().and_then(own_title);
        let kind = said.title.as_deref().and_then(own_title);
        let told = said.subtitle.as_ref().and_then(Option::as_deref);
        let subtitle = told
            .and_then(own_title)
            .or_else(|| kind.clone().filter(|_| task.is_some()));
        Self {
            child: Child::OfProvider(said.id.clone()),
            provider: said.provider.clone(),
            label: task.or(kind),
            subtitle,
            state: match said.status {
                Status::Running => State::Running,
                Status::Failed => State::Failed,
                Status::Completed | Status::Canceled => State::Done,
            },
            is_finished: said.status != Status::Running,
            workspace: None,
            created_at: Time::parse(&said.created_at),
        }
    }

    /// Whether opening it leaves the workspace that is to see.
    pub fn is_elsewhere(&self, here: &WorkspaceKey) -> bool {
        let on_other_host = self.other_host(&here.host).is_some();
        on_other_host || self.workspace.as_ref().is_some_and(|own| *own != here.id)
    }

    /// The daemon that has it, if that is not `host`.
    pub fn other_host(&self, host: &HostId) -> Option<&HostId> {
        match &self.child {
            Child::Agent(key) => Some(key.host()).filter(|own| *own != host),
            Child::OfProvider(_) => None,
        }
    }
}

/// The agent of the same daemon that started this one.
pub fn starter_of<'a>(agent: &'a Agent, host: &'a HostId) -> Option<&'a str> {
    parent_of(agent, host)
}

/// An agent that failed goes on to show it here, also after somebody saw it.
fn state_of(agent: &Agent) -> State {
    if !matches!(agent.turn, Turn::Idle { .. }) {
        State::Running
    } else if agent.said.status == AgentStatus::Error {
        State::Failed
    } else if waits_for(agent) > 0 {
        State::Waiting
    } else {
        State::Done
    }
}

fn waits_for(agent: &Agent) -> i64 {
    let waiting_on = agent.said.waiting_on;
    waiting_on.unwrap_or_else(|| runs_in_background(agent))
}

fn runs_in_background(agent: &Agent) -> i64 {
    let work = agent.said.background_work.as_ref();
    work.map_or(0, |work| work.running_count.unwrap_or(work.count))
}

/// A part of what the button above the message box says.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Part {
    /// `None` if there is nothing to point out.
    pub state: Option<State>,
    pub text: String,
}

/// One part for each state that something is in, or how many there are if all are done.
pub fn summary(rows: &[Row]) -> Vec<Part> {
    let active = State::ALL.into_iter().filter(|state| *state != State::Done);
    let parts = active.filter_map(|state| {
        let count = rows.iter().filter(|row| row.state == state).count();
        (count > 0).then(|| Part {
            state: Some(state),
            text: counted(state, count),
        })
    });
    let parts: Vec<_> = parts.collect();
    if !parts.is_empty() {
        return parts;
    }
    let plural = if rows.len() == 1 { "" } else { "s" };
    vec![Part {
        state: None,
        text: format!("{} subagent{plural}", rows.len()),
    }]
}

fn counted(state: State, count: usize) -> String {
    let what = match state {
        State::NeedsInput if count == 1 => "needs input",
        State::NeedsInput => "need input",
        State::Failed => "failed",
        State::Attention => "ready to review",
        State::Running => "working",
        State::Waiting => "waiting",
        State::Done => "done",
    };
    format!("{count} {what}")
}

/// What the user is asked before something happens to a subagent.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Doubt {
    pub title: &'static str,
    pub message: String,
}

/// `None` if the agent is not known any more.
pub fn before_archiving(agent: Option<&Agent>) -> Doubt {
    let name = name_of(agent).unwrap_or_else(|| "this subagent".into());
    let works = agent.is_some_and(|agent| {
        agent.said.status == AgentStatus::Running || runs_in_background(agent) > 0
    });
    let has_work = agent
        .and_then(|agent| agent.said.background_work.as_ref())
        .is_some_and(|work| work.count > 0);
    let message = if works {
        format!(
            "{name} is still running. Archiving it will stop the subagent and remove it from the \
             track."
        )
    } else if has_work {
        format!("Archiving {name} will stop its background work and remove it from the track.")
    } else {
        format!("Remove {name} from the track. The subagent will be archived.")
    };
    Doubt {
        title: if works {
            "Archive running subagent?"
        } else {
            "Archive subagent?"
        },
        message,
    }
}

/// `None` if the agent is not known any more.
pub fn before_detaching(agent: Option<&Agent>) -> Doubt {
    let name = name_of(agent).unwrap_or_else(|| "This subagent".into());
    Doubt {
        title: "Detach subagent?",
        message: format!("{name} will leave this track and continue as a standalone agent."),
    }
}

/// `None` until it has a name of its own.
pub fn name_of(agent: Option<&Agent>) -> Option<String> {
    own_title(agent?.said.title.as_deref()?)
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::*;
    use crate::testing;

    const LABEL: &str = "paseo.parent-agent-id";

    fn child(id: &str, minute: u32, more: &Value) -> Agent {
        let mut all = json!({ "labels": { LABEL: "parent" } });
        let more = more.as_object().unwrap().clone();
        all.as_object_mut().unwrap().extend(more);
        testing::agent(id, "here", minute, &all)
    }

    fn inside(id: &str, minute: u32, more: &Value) -> Subagent {
        let time = format!("2026-01-01T00:{minute:02}:00.000Z");
        let mut said = json!({
            "id": id, "parentAgentId": "parent", "provider": "mock", "title": "Explore",
            "description": null, "status": "running", "createdAt": time, "updatedAt": time,
            "toolCallId": null,
        });
        let more = more.as_object().unwrap().clone();
        said.as_object_mut().unwrap().extend(more);
        Subagent {
            said: serde_json::from_value(said).unwrap(),
            is_put_away: false,
        }
    }

    fn all(agents: &[Agent], subagents: &Shown) -> Vec<Row> {
        let parent = Parent::Agent("parent".into());
        let host = HostId("host".into());
        let agents = agents.iter().map(|agent| (&host, agent));
        rows(&parent, &host, agents, subagents)
    }

    fn one(more: &Value) -> Row {
        all(&[child("a", 1, more)], &Shown::default()).remove(0)
    }

    fn one_inside(more: &Value) -> Row {
        all(&[], &Shown::new(true, [inside("a", 1, more)])).remove(0)
    }

    #[test]
    fn both_kinds_are_in_one_list_by_age() {
        let elsewhere = json!({ "labels": { LABEL: "parent", "paseo.parent-server-id": "other" } });
        let agents = [
            child("late", 3, &json!({})),
            child("early", 1, &json!({})),
            child(
                "gone",
                1,
                &json!({ "archivedAt": "2026-01-01T00:02:00.000Z" }),
            ),
            child("hidden", 1, &json!({ "background": true })),
            child("of another", 1, &elsewhere),
            child("first", 0, &json!({ "labels": {} })),
        ];
        let nested = inside("nested", 0, &json!({ "parentSubagentId": "inside" }));
        let subagents = Shown::new(true, [inside("inside", 2, &json!({})), nested]);
        let ids = |rows: &[Row]| -> Vec<String> {
            rows.iter().map(|row| row.child.id().to_owned()).collect()
        };
        assert_eq!(ids(&all(&agents, &subagents)), ["early", "inside", "late"]);
        let parent = Parent::Subagent {
            agent: "parent".into(),
            id: "inside".into(),
        };
        let host = HostId("host".into());
        let own = rows(
            &parent,
            &host,
            agents.iter().map(|agent| (&host, agent)),
            &subagents,
        );
        assert_eq!(ids(&own), ["nested"]);
    }

    #[test]
    fn a_task_says_more_than_a_kind() {
        for (said, label, subtitle) in [
            (json!({}), Some("Explore"), None),
            (
                json!({ "description": " Find it " }),
                Some("Find it"),
                Some("Explore"),
            ),
            (json!({ "description": "New agent" }), Some("Explore"), None),
            (
                json!({ "description": "Find it", "subtitle": "small" }),
                Some("Find it"),
                Some("small"),
            ),
            (json!({ "title": null }), None, None),
        ] {
            let row = one_inside(&said);
            assert_eq!(row.label.as_deref(), label, "{said}");
            assert_eq!(row.subtitle.as_deref(), subtitle, "{said}");
        }
    }

    #[test]
    fn a_mark_says_what_a_subagent_does() {
        for (said, state, is_finished) in [
            (json!({}), State::Done, true),
            (json!({ "status": "running" }), State::Running, false),
            (json!({ "status": "error" }), State::Failed, true),
            (json!({ "status": "closed" }), State::Done, true),
            (json!({ "status": "initializing" }), State::Done, false),
            (json!({ "waitingOn": 1 }), State::Waiting, false),
            (
                json!({ "backgroundWork": { "count": 1 } }),
                State::Waiting,
                false,
            ),
            // Nothing runs, but it can still go on.
            (
                json!({ "backgroundWork": { "count": 1, "runningCount": 0 } }),
                State::Done,
                false,
            ),
            // Whether the user saw it makes no difference.
            (json!({ "requiresAttention": true }), State::Done, true),
        ] {
            // The turn is what the daemon says of it.
            let mut agent = child("a", 1, &said);
            if agent.said.status == AgentStatus::Running {
                agent.turn = Turn::Open(Default::default());
            }
            let row = Row::of_agent(&HostId("host".into()), &agent);
            assert_eq!((row.state, row.is_finished), (state, is_finished), "{said}");
        }
        for (status, state) in [
            ("running", State::Running),
            ("failed", State::Failed),
            ("completed", State::Done),
            ("canceled", State::Done),
        ] {
            let row = one_inside(&json!({ "status": status }));
            assert_eq!(row.state, state);
            assert_eq!(row.is_finished, status != "running");
        }
    }

    #[test]
    fn the_button_counts_each_state_by_itself() {
        let row = |status: &str| one_inside(&json!({ "status": status }));
        let says = |rows: &[Row]| -> Vec<String> {
            summary(rows).into_iter().map(|part| part.text).collect()
        };
        let [works, failed, done] = ["running", "failed", "completed"].map(row);
        assert_eq!(says(std::slice::from_ref(&done)), ["1 subagent"]);
        assert_eq!(says(&[done.clone(), done.clone()]), ["2 subagents"]);
        let waits = one(&json!({ "waitingOn": 2 }));
        let mixed = [works.clone(), done, waits, works, failed];
        assert_eq!(says(&mixed), ["1 failed", "2 working", "1 waiting"]);
    }

    #[test]
    fn the_user_hears_what_archiving_does() {
        let of = |more: &Value| before_archiving(Some(&child("a", 1, more)));
        let doubt = of(&json!({ "title": "Fix it" }));
        assert_eq!(doubt.title, "Archive subagent?");
        assert_eq!(
            doubt.message,
            "Remove Fix it from the track. The subagent will be archived."
        );
        let doubt = of(&json!({ "status": "running" }));
        assert_eq!(doubt.title, "Archive running subagent?");
        assert!(doubt.message.starts_with("this subagent is still running."));
        let work = json!({ "count": 1, "runningCount": 0 });
        let doubt = of(&json!({ "backgroundWork": work }));
        assert_eq!(
            doubt.message,
            "Archiving this subagent will stop its background work and remove it from the track."
        );
        assert_eq!(
            before_detaching(None).message,
            "This subagent will leave this track and continue as a standalone agent."
        );
    }

    #[test]
    fn a_subagent_can_work_elsewhere() {
        let mut row = one(&json!({}));
        let at = |id: &str| WorkspaceKey {
            host: HostId("host".into()),
            id: id.into(),
        };
        assert!(!row.is_elsewhere(&at("here")));
        assert!(row.is_elsewhere(&at("there")));
        row.workspace = None;
        assert!(!row.is_elsewhere(&at("there")));
    }

    #[test]
    fn a_subagent_can_be_on_another_host() {
        let [host, other] = ["host", "other"].map(|id| HostId(id.into()));
        let ours = json!({ "labels": { LABEL: "parent", "paseo.parent-server-id": "host" } });
        let (own, theirs) = (child("a", 1, &ours), child("a", 2, &json!({})));
        let there = child("b", 0, &ours);
        let agents = [(&host, &own), (&other, &theirs), (&other, &there)];
        let parent = Parent::Agent("parent".into());
        let rows = rows(&parent, &host, agents.into_iter(), &Shown::default());
        let hosts: Vec<_> = rows.iter().map(|row| row.other_host(&host)).collect();
        assert_eq!(hosts, [Some(&other), None]);
        let here = WorkspaceKey {
            host,
            id: rows[0].workspace.clone().unwrap_or_default(),
        };
        assert!(rows[0].is_elsewhere(&here), "only its ID is the same");
    }
}
