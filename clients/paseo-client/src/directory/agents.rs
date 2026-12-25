//! The agents that are not archived.

use std::collections::BTreeMap;
use std::sync::Arc;

use paseo_protocol::{
    AgentSnapshotPayload, AgentUpdateMessagePayload, FetchAgentsResponseMessagePayloadEntriesItem,
    ProjectPlacementPayload,
};

use super::turn::{StopId, Turn, TurnNews};

#[derive(Debug, Clone, PartialEq)]
pub struct Agent {
    pub said: AgentSnapshotPayload,
    pub placement: Placement,
    pub turn: Turn,
    /// The user asked it to stop, and it has not yet.
    pub stopping: Option<StopId>,
}

/// Where an agent belongs.
#[derive(Debug, Clone, PartialEq)]
pub enum Placement {
    Project(Box<ProjectPlacementPayload>),
    /// Its workspace belongs to no project.
    Nowhere,
    /// The daemon did not say. Its folder is all there is to go by.
    Unsaid,
}

impl From<Option<ProjectPlacementPayload>> for Placement {
    fn from(said: Option<ProjectPlacementPayload>) -> Self {
        said.map_or(Self::Nowhere, |project| Self::Project(Box::new(project)))
    }
}

/// Copies share their agents, so they cost little.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Agents(Arc<BTreeMap<String, Arc<Agent>>>);

impl FromIterator<Agent> for Agents {
    fn from_iter<I: IntoIterator<Item = Agent>>(agents: I) -> Self {
        let agents = agents.into_iter();
        let own = agents.map(|agent| (agent.said.id.clone(), Arc::new(agent)));
        Self(Arc::new(own.collect()))
    }
}

impl Agents {
    pub fn get(&self, id: &str) -> Option<&Agent> {
        self.0.get(id).map(|agent| &**agent)
    }

    pub fn iter(&self) -> impl Iterator<Item = &Agent> {
        self.0.values().map(|agent| &**agent)
    }

    pub(super) fn all(&self) -> &BTreeMap<String, Arc<Agent>> {
        &self.0
    }

    pub(super) fn of(agents: impl IntoIterator<Item = Agent>) -> Self {
        let agents = agents.into_iter();
        let all = agents.map(|agent| (agent.said.id.clone(), Arc::new(agent)));
        Self(Arc::new(all.collect()))
    }

    /// Adds those that are not here yet.
    pub(super) fn add_missing(&mut self, others: &Self) {
        let own = Arc::make_mut(&mut self.0);
        for (id, agent) in &*others.0 {
            own.entry(id.clone()).or_insert_with(|| agent.clone());
        }
    }

    pub(super) fn clear(&mut self) {
        self.0 = Arc::default();
    }

    /// Takes an agent from a page of the directory, whatever was known of it.
    pub(super) fn put(&mut self, entry: &FetchAgentsResponseMessagePayloadEntriesItem) {
        let agent = Agent {
            said: entry.agent.clone(),
            placement: entry.project.clone().into(),
            turn: Turn::said(&entry.agent),
            stopping: None,
        };
        Arc::make_mut(&mut self.0).insert(entry.agent.id.clone(), Arc::new(agent));
    }

    pub(super) fn insert(&mut self, agent: Agent) {
        Arc::make_mut(&mut self.0).insert(agent.said.id.clone(), Arc::new(agent));
    }

    pub(super) fn remove(&mut self, id: &str) {
        if self.0.contains_key(id) {
            Arc::make_mut(&mut self.0).remove(id);
        }
    }

    /// Follows the turns from before a refresh. What came in between only counts by its result.
    pub(super) fn follow_turns_of(&mut self, before: &Self) {
        for (id, agent) in Arc::make_mut(&mut self.0) {
            let said = Turn::said(&agent.said);
            let (turn, stopping) = follow(before.get(id), said);
            if agent.turn != turn || agent.stopping != stopping {
                let agent = Arc::make_mut(agent);
                (agent.turn, agent.stopping) = (turn, stopping);
            }
        }
    }

    /// Whether that changed anything.
    pub(super) fn hear_turn(&mut self, id: &str, news: TurnNews) -> bool {
        let Some(known) = self.get(id) else {
            return false;
        };
        let stopping = known
            .stopping
            .filter(|_| known.turn.still_stops_with(&news));
        let turn = known.turn.clone().hear(news);
        if turn == known.turn && stopping == known.stopping {
            return false;
        }
        if let Some(agent) = Arc::make_mut(&mut self.0).get_mut(id) {
            let agent = Arc::make_mut(agent);
            (agent.turn, agent.stopping) = (turn, stopping);
        }
        true
    }

    /// The user wants an agent to stop.
    pub(super) fn stop(&mut self, id: &str, stop: StopId) {
        if let Some(agent) = Arc::make_mut(&mut self.0).get_mut(id) {
            Arc::make_mut(agent).stopping = Some(stop);
        }
    }

    /// The daemon answered that, whatever it said.
    pub(super) fn stopped(&mut self, id: &str, stop: StopId) {
        if let Some(agent) = Arc::make_mut(&mut self.0).get_mut(id)
            && agent.stopping == Some(stop)
        {
            Arc::make_mut(agent).stopping = None;
        }
    }

    /// A change that waited for a page. Unlike a later one, it has the last word on the workspace.
    pub(super) fn apply_to_page(&mut self, update: AgentUpdateMessagePayload) {
        self.take(update, false);
    }

    pub(super) fn apply(&mut self, update: AgentUpdateMessagePayload) {
        self.take(update, true);
    }

    fn take(&mut self, update: AgentUpdateMessagePayload, keeps_workspace: bool) {
        let update = match update {
            AgentUpdateMessagePayload::Remove(gone) => return self.remove(&gone.agent_id),
            AgentUpdateMessagePayload::Upsert(update) => *update,
        };
        self.accept(update.agent, update.project, keeps_workspace);
    }

    /// `project` is `None` if the daemon did not say it.
    pub(super) fn accept(
        &mut self,
        said: AgentSnapshotPayload,
        project: Option<Option<ProjectPlacementPayload>>,
        keeps_workspace: bool,
    ) {
        let id = said.id.clone();
        let agent = match self.get(&id) {
            Some(known) if is_older(&said, &known.said) => match with_numbers_of(known, said) {
                Some(agent) => agent,
                None => return,
            },
            known => {
                let mut said = said;
                if keeps_workspace && said.workspace_id.is_none() {
                    said.workspace_id = known.and_then(|known| known.said.workspace_id.clone());
                }
                let placement = match (project, known) {
                    (Some(said), _) => said.into(),
                    (None, Some(known)) => known.placement.clone(),
                    (None, None) => Placement::Unsaid,
                };
                let (turn, stopping) = follow(known, Turn::said(&said));
                Agent {
                    said,
                    placement,
                    turn,
                    stopping,
                }
            }
        };
        Arc::make_mut(&mut self.0).insert(id, Arc::new(agent));
    }
}

/// The turn of an agent, now that the daemon says this of it, and whether it is still being stopped.
fn follow(known: Option<&Agent>, said: Turn) -> (Turn, Option<StopId>) {
    let Some(known) = known else {
        return (said, None);
    };
    let stopping = known.stopping;
    let stopping = stopping.filter(|_| known.turn.still_stops_after(&said));
    (known.turn.clone().follow(said), stopping)
}

/// The daemon writes all times alike, so they compare as text.
fn is_older(update: &AgentSnapshotPayload, known: &AgentSnapshotPayload) -> bool {
    update.updated_at < known.updated_at
}

/// The daemon reports usage without a new time, so an update that looks older can still have the
/// newest numbers. `None` if they are the same.
fn with_numbers_of(known: &Agent, update: AgentSnapshotPayload) -> Option<Agent> {
    let usage = update
        .last_usage
        .filter(|usage| known.said.last_usage.as_ref() != Some(usage));
    let metrics = update
        .session_metrics
        .filter(|metrics| known.said.session_metrics.as_ref() != Some(metrics));
    if usage.is_none() && metrics.is_none() {
        return None;
    }
    let mut agent = known.clone();
    if usage.is_some() {
        agent.said.last_usage = usage;
    }
    if metrics.is_some() {
        agent.said.session_metrics = metrics;
    }
    Some(agent)
}
