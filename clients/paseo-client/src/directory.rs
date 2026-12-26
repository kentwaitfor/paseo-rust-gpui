//! The projects, workspaces and agents of a daemon, kept up to date.
//!
//! After each connection the directory asks for what changed since it was last up to date, page by
//! page. What the daemon tells meanwhile waits, and then goes on top. What is there stays to see
//! until then, also without a connection.

mod agents;
mod archiving;
mod choices;
mod kept;
mod place;
mod refresh;
mod turn;
mod workspaces;

pub use agents::{Agent, Agents, Placement};
pub use archiving::{ArchiveWish, Wanted, WishId, WishNews};
pub use choices::{Choice, Chosen, Done, Notice, Tone};
pub use kept::KeptAgent;
pub(crate) use turn::TurnNews;
pub use turn::{OpenTurn, StopId, Turn};
pub use workspaces::{Intent, IntentId, Workspaces};

use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::Arc;
use std::time::Duration;

use paseo_protocol::{
    AgentSnapshotPayload, AgentUpdateMessagePayload, CreationSnapshotWorkspace,
    CreationSnapshotWorkspaceStatus, FetchAgentsRequestMessage, FetchAgentsRequestMessagePage,
    FetchAgentsRequestMessageScope, FetchAgentsRequestMessageSortItem,
    FetchAgentsRequestMessageSortItemDirection, FetchAgentsRequestMessageSortItemKey,
    FetchAgentsRequestMessageSubscribe, FetchAgentsRequestMessageSync,
    FetchWorkspacesRequestMessage, FetchWorkspacesRequestMessagePage,
    FetchWorkspacesRequestMessageSortItem, FetchWorkspacesRequestMessageSortItemDirection,
    FetchWorkspacesRequestMessageSortItemKey, FetchWorkspacesRequestMessageSubscribe,
    ProjectListRequestMessage, SessionEventSubscription, SessionEventsSetSubscriptionRequest,
    SessionOutboundMessage, WorkspaceProjectDescriptorPayload,
};

use serde::{Deserialize, Serialize};

use crate::cache::{Content, DirectoryNews, KeptDirectory, Kind};
use crate::connection::{Connection, Effect, QuestionId, State, SubscriptionId};
use crate::questions::{Failure, Question};
use crate::time::Moment;
use archiving::Archiving;
use choices::Choices;
use place::{Place, advance};
use refresh::{AgentsRefresh, WorkspacesRefresh};
use workspaces::Change;

const PAGE: i64 = 200;

/// How far one half of the directory is.
#[derive(Debug, Clone, Default, PartialEq)]
pub enum Progress {
    /// Nothing asked for it since the last connection.
    #[default]
    Waiting,
    Loading,
    Ready,
    Failed(Failure),
}

/// What there is to see right now. Copies cost little.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Shown {
    pub agents: Agents,
    pub workspaces: Workspaces,
    /// What the user wants of agents that are not so yet, by their IDs.
    pub archiving: Arc<BTreeMap<String, Wanted>>,
    pub agents_progress: Progress,
    pub workspaces_progress: Progress,
    /// What the user chose for the agents, before they say so themselves.
    pub wanted: Chosen,
}

/// Keeps the directory of one daemon up to date over its connection, for as long as it is wanted.
///
/// Hand every effect of the connection to [`Directory::hear`].
#[derive(Default)]
pub struct Directory {
    shown: Shown,
    /// The agents as the daemon has them, without what the user wants of them.
    known: Agents,
    archiving: Archiving,
    has_changed: bool,
    places: Places,
    wanted: bool,
    session: Option<Session>,
    /// How often each agent came or went.
    versions: HashMap<String, u64>,
    /// The agents that went since somebody asked.
    gone: HashSet<String>,
    /// All agents were there once. Before that, a missing one says nothing.
    had_agents: bool,
    had_workspaces: bool,
    stops: u64,
    choices: Choices,
    /// It waits for what was kept on the disk. Nothing is asked for before.
    awaits_kept: bool,
    early: Option<Early>,
    /// Agents that somebody looked for on the disk since all of them came.
    sought: HashSet<String>,
    keeping: Keeping,
}

/// What is asked for already while the directory waits for the disk.
struct Early {
    events: [SubscriptionId; 2],
    held: Vec<Change>,
}

/// What of the directory is on the disk, or on its way there.
#[derive(Default)]
struct Keeping {
    agents: Agents,
    workspaces: Workspaces,
    places: Places,
    /// A refresh was complete, so all of it can take the place of what is there.
    is_whole: bool,
}

/// Up to where each kind is known without a gap.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Places {
    agents: Option<Place>,
    projects: Option<Place>,
    workspaces: Option<Place>,
}

/// What runs over the current connection.
struct Session {
    can: Can,
    subscriptions: Subscriptions,
    agents: Option<Running<AgentsRefresh>>,
    /// Looks at all agents once more, without a new subscription. Only the last refresh of agents
    /// counts, so this and the one above do not run together.
    look: Option<Look>,
    /// That took the place of a refresh whose subscription the daemon has yet to grant.
    awaits_agents: bool,
    workspaces: Option<Running<WorkspacesRefresh>>,
    projects: Option<QuestionId>,
    /// Pages of agents for refreshes that are given up. If they fail, the original says so, even
    /// though the next refresh runs.
    old_pages: Vec<QuestionId>,
    /// One half of the last refresh failed.
    has_failed: bool,
    /// A refresh was complete. Before that, a change says nothing about what came before it.
    is_complete: bool,
}

/// What the daemon knows to do.
#[derive(Debug, Clone, Copy)]
struct Can {
    list_projects: bool,
    sync: bool,
    background: bool,
}

fn can(connection: &Connection) -> Option<Can> {
    let server = connection.server()?;
    Some(Can {
        list_projects: server.can("projectList"),
        sync: server.can("directorySync"),
        background: server.can("backgroundWorkspaces"),
    })
}

struct Subscriptions {
    agents: SubscriptionId,
    workspaces: SubscriptionId,
    events: [SubscriptionId; 2],
}

struct Look {
    refresh: AgentsRefresh,
    page: QuestionId,
}

struct Running<T> {
    refresh: T,
    /// The next page. The first comes with the subscription.
    page: Option<QuestionId>,
}

impl Directory {
    pub fn shown(&self) -> &Shown {
        &self.shown
    }

    /// Whether anything is different since the last call.
    pub fn take_changed(&mut self) -> bool {
        let has_changed = std::mem::take(&mut self.has_changed);
        if has_changed && self.choices.follow(&self.shown.agents) {
            self.shown.wanted = self.choices.wanted();
        }
        has_changed
    }

    /// Chooses something for an agent, and shows it before the daemon agrees.
    pub fn choose(
        &mut self,
        now: Moment,
        connection: &mut Connection,
        agent: &str,
        choice: Choice,
        done: Done,
    ) {
        let agents = &self.shown.agents;
        self.choices
            .choose(now, connection, agents, agent, choice, done);
        self.show_choices();
    }

    fn show_choices(&mut self) {
        self.shown.wanted = self.choices.wanted();
        self.has_changed = true;
    }

    /// When [`Self::tick`] has something to do.
    pub fn wake_at(&self) -> Option<Duration> {
        let both = [self.choices.wake_at(), self.archiving_wake_at()];
        both.into_iter().flatten().min()
    }

    pub fn tick(&mut self, now: Moment, connection: &mut Connection) {
        self.archiving_tick(now, connection);
        if self.choices.tick(now) {
            self.show_choices();
        }
    }

    /// Whether an agent or its workspace is archived, as far as that is known.
    pub fn is_archived(&self, agent: &str) -> bool {
        if !self.had_agents {
            return false;
        }
        let Some(agent) = self.shown.agents.get(agent) else {
            return true;
        };
        let workspace = agent.said.workspace_id.as_deref();
        agent.said.archived_at.iter().flatten().next().is_some()
            || self.had_workspaces
                && workspace.is_some_and(|id| self.shown.workspaces.get(id).is_none())
    }

    pub(crate) fn turn(&self, agent: &str) -> Option<&Turn> {
        self.shown.agents.get(agent).map(|agent| &agent.turn)
    }

    pub(crate) fn waits_for_permission(&self, agent: &str) -> bool {
        let agent = self.shown.agents.get(agent);
        agent.is_some_and(|agent| !agent.said.pending_permissions.is_empty())
    }

    pub(crate) fn hear_turn(&mut self, agent: &str, news: TurnNews) {
        if self.known.hear_turn(agent, news) {
            self.has_changed = true;
            self.show();
        }
    }

    /// The agents that went since the last call.
    pub(crate) fn take_gone(&mut self) -> HashSet<String> {
        std::mem::take(&mut self.gone)
    }

    /// Changes whenever the agent comes or goes.
    pub(crate) fn version(&self, agent: &str) -> u64 {
        self.versions.get(agent).copied().unwrap_or_default()
    }

    /// Somebody looks for this agent on the disk. If it is not among those that the daemon has, what
    /// was asked for before is not about it any more.
    pub(crate) fn seek(&mut self, agent: &str) {
        if self.known.get(agent).is_none() {
            self.sought.insert(agent.into());
        }
    }

    /// Takes what came with a chat, unless the agent came or went since it had this version.
    pub(crate) fn take_agent(&mut self, version: u64, said: &AgentSnapshotPayload) {
        if self.version(&said.id) == version {
            self.accept_agent(said.clone());
        }
    }

    /// Puts what the user wants on top of what the daemon has.
    fn show(&mut self) {
        self.shown.agents = self.archiving.show(&self.known);
        let wanted = self.archiving.wanted();
        if *self.shown.archiving != wanted {
            self.shown.archiving = Arc::new(wanted);
        }
    }

    fn apply_agent(&mut self, update: AgentUpdateMessagePayload) {
        let id = match &update {
            AgentUpdateMessagePayload::Remove(gone) => gone.agent_id.clone(),
            AgentUpdateMessagePayload::Upsert(update) => update.agent.id.clone(),
        };
        let moved = match &update {
            AgentUpdateMessagePayload::Remove(gone) => {
                self.gone.insert(gone.agent_id.clone());
                Some(&gone.agent_id)
            }
            AgentUpdateMessagePayload::Upsert(update) => {
                let id = &update.agent.id;
                self.known.get(id).is_none().then_some(id)
            }
        };
        if let Some(id) = moved {
            *self.versions.entry(id.clone()).or_default() += 1;
        }
        self.known.apply(update);
        self.agent_changed(&id);
    }

    pub fn set_wanted(&mut self, now: Moment, connection: &mut Connection, wanted: bool) {
        if self.wanted == wanted {
            return;
        }
        self.wanted = wanted;
        if wanted {
            self.start(now, connection);
        } else {
            self.stop(now, connection);
        }
        self.show();
    }

    /// From now on nothing is asked for until [`Self::restore`], so that the daemon only has to tell
    /// what changed.
    pub fn await_kept(&mut self) {
        self.awaits_kept = true;
    }

    /// Shows what was kept on the disk, until the daemon tells more.
    pub fn restore(&mut self, now: Moment, connection: &mut Connection, kept: KeptDirectory) {
        if !std::mem::take(&mut self.awaits_kept) {
            return;
        }
        let agents = Agents::of(kept.agents.into_iter().map(KeptAgent::into_agent));
        let mut workspaces = Workspaces::default();
        for workspace in kept.workspaces {
            workspaces.put(workspace);
        }
        for project in kept.projects {
            workspaces.put_project(project);
        }
        self.known.add_missing(&agents);
        self.shown.workspaces.restore(&workspaces);
        self.places = kept.places.clone();
        self.keeping = Keeping {
            agents,
            workspaces,
            places: kept.places,
            is_whole: false,
        };
        self.has_changed = true;
        if let Some((early, can)) = self.early.take().zip(can(connection)) {
            let mut session = self.ask(now, connection, can, early.events);
            if let Some(running) = &mut session.workspaces {
                running.refresh.held = early.held;
            }
            self.session = Some(session);
        }
        self.start(now, connection);
        self.show();
    }

    /// What has to be kept on the disk since the last call.
    pub fn take_unkept(&mut self) -> Option<DirectoryNews> {
        if self.awaits_kept {
            return None;
        }
        let next = Keeping {
            agents: self.known.clone(),
            workspaces: self.shown.workspaces.clone(),
            places: self.places.clone(),
            is_whole: false,
        };
        let mut before = std::mem::replace(&mut self.keeping, next);
        let is_whole = before.is_whole;
        if is_whole {
            before = Keeping::default();
        }
        let next = &self.keeping;
        let mut news = DirectoryNews {
            is_whole,
            ..DirectoryNews::default()
        };
        let (old, new) = (before.agents.all(), next.agents.all());
        compare(&mut news, Kind::Agent, old, new, Content::Agent);
        let (old, new) = (&before.workspaces, &next.workspaces);
        let kind = Kind::Workspace;
        compare(
            &mut news,
            kind,
            &old.workspaces,
            &new.workspaces,
            Content::Workspace,
        );
        let kind = Kind::Project;
        compare(
            &mut news,
            kind,
            &old.projects,
            &new.projects,
            Content::Project,
        );
        if is_whole || before.places != next.places {
            let places = Content::Places(next.places.clone());
            news.puts.push((Kind::Places, String::new(), places));
        }
        (!news.puts.is_empty() || !news.deletes.is_empty()).then_some(news)
    }

    /// Asks for what is new again, unless that runs already.
    pub fn refresh(&mut self, now: Moment, connection: &mut Connection) {
        let runs = |one: &Session| one.agents.is_some() || one.workspaces.is_some();
        let Some(old) = self.session.take_if(|one| !runs(one) || one.has_failed) else {
            return;
        };
        let page = old.workspaces.as_ref().and_then(|one| one.page);
        for question in [old.projects, page].into_iter().flatten() {
            connection.forget(question);
        }
        let own = old.subscriptions;
        let mut session = self.ask(now, connection, old.can, own.events);
        connection.unsubscribe(now, own.agents);
        connection.unsubscribe(now, own.workspaces);
        session.is_complete = old.is_complete;
        session.old_pages = old.old_pages;
        let mut is_released = old.awaits_agents;
        // What waited for the last attempt waits for this one.
        if let (Some(old), Some(new)) = (old.workspaces, &mut session.workspaces) {
            new.refresh.held = old.refresh.held;
        }
        if let (Some(old), Some(new)) = (old.agents, &mut session.agents) {
            new.refresh.held = old.refresh.held;
            is_released |= old.page.is_none();
            session.old_pages.extend(old.page);
        }
        if is_released {
            // The original takes the end of its own old subscription for a failure of the new.
            self.shown.agents_progress = Progress::Failed(Failure::Lost {
                reason: "Subscription released".into(),
                sent: true,
            });
        }
        if let (Some(look), Some(new)) = (old.look, &mut session.agents) {
            new.refresh.held = look.refresh.held;
            session.old_pages.push(look.page);
        }
        self.session = Some(session);
    }

    /// Whether a usual refresh runs that did not fail so far.
    fn is_refreshing(&self) -> bool {
        let runs = |one: &Session| one.agents.is_some() || one.workspaces.is_some();
        let session = self.session.as_ref();
        self.early.is_some() || session.is_some_and(|one| runs(one) && !one.has_failed)
    }

    /// Looks at all agents again, in place of a refresh of them that runs. `None` if nobody wants
    /// the directory.
    fn refresh_agents(&mut self, now: Moment, connection: &mut Connection) -> Option<QuestionId> {
        let session = self.session.as_mut()?;
        let mut refresh = AgentsRefresh::default();
        if let Some(old) = session.agents.take() {
            refresh.held = old.refresh.held;
            session.awaits_agents = old.page.is_none();
            session.old_pages.extend(old.page);
        }
        if let Some(old) = session.look.take() {
            refresh.held = old.refresh.held;
            session.old_pages.push(old.page);
        }
        let from = self.places.agents.as_ref();
        let page = connection.ask(now, ask_agents(session.can, from, None, false));
        session.look = Some(Look { refresh, page });
        self.shown.agents_progress = Progress::Loading;
        self.has_changed = true;
        Some(page)
    }

    /// Shows what the user wants of a workspace, before the daemon follows.
    pub fn intend(&mut self, workspace: &str, intent: Intent) -> IntentId {
        self.has_changed = true;
        self.shown.workspaces.intend(workspace, intent)
    }

    pub fn agreed(&mut self, id: &IntentId) {
        self.shown.workspaces.agreed(id);
    }

    pub fn refused(&mut self, id: &IntentId) {
        self.has_changed = true;
        self.shown.workspaces.refused(id);
    }

    /// Shows that the user wants an agent to stop, until the daemon answers or the turn is over.
    pub fn stop_agent(&mut self, agent: &str) -> StopId {
        self.has_changed = true;
        self.stops += 1;
        let stop = StopId(self.stops);
        self.known.stop(agent, stop);
        self.show();
        stop
    }

    /// The daemon answered that, whatever it said.
    pub fn agent_stopped(&mut self, agent: &str, stop: StopId) {
        self.has_changed = true;
        self.known.stopped(agent, stop);
        self.show();
    }

    /// Takes what the daemon says of an agent in the answer to something else.
    pub fn accept_agent(&mut self, said: AgentSnapshotPayload) {
        self.has_changed = true;
        let id = said.id.clone();
        self.known.accept(said, None, false);
        self.agent_changed(&id);
        self.show();
    }

    /// Takes a project that the daemon just added.
    pub fn accept_project(&mut self, said: WorkspaceProjectDescriptorPayload) {
        self.has_changed = true;
        self.shown.workspaces.put_project(said);
    }

    /// Takes a workspace that the daemon just made. `will_work` if an agent starts in it. The answer can
    /// come after the first changes of the workspace. So it counts only if the workspace is new here.
    pub fn accept_workspace(&mut self, mut said: CreationSnapshotWorkspace, will_work: bool) {
        self.has_changed = true;
        if will_work {
            said.status = CreationSnapshotWorkspaceStatus::Running;
        }
        self.shown.workspaces.put_if_missing(Arc::new(said));
        self.show();
    }

    /// Takes what is for the directory, and gives back everything else.
    pub fn hear(
        &mut self,
        now: Moment,
        connection: &mut Connection,
        effect: Effect,
    ) -> Option<Effect> {
        let rest = self.hear_own(now, connection, effect);
        self.pursue(now, connection);
        self.show();
        rest
    }

    fn hear_own(
        &mut self,
        now: Moment,
        connection: &mut Connection,
        effect: Effect,
    ) -> Option<Effect> {
        if let Effect::Answer(id, answer) = &effect
            && self.hear_archiving(now, connection, *id, answer)
        {
            return None;
        }
        match &effect {
            Effect::Interrupted | Effect::State(State::Closed) => {
                self.stop(now, connection);
                return Some(effect);
            }
            Effect::State(State::Connected) => {
                self.start(now, connection);
                self.archiving_came_back();
                return Some(effect);
            }
            _ => {}
        }
        let effect = match effect {
            Effect::Answer(id, answer) if self.choices.is_asked(id) => {
                self.choices.answered(now, connection, id, answer);
                self.show_choices();
                return None;
            }
            effect => effect,
        };
        if let Some(early) = &mut self.early {
            match &effect {
                Effect::Snapshot(id, _) | Effect::Refused(id, _) if early.events.contains(id) => {}
                Effect::Update(id, message) if early.events.contains(id) => {
                    early.held.extend(change_of(message));
                }
                _ => return Some(effect),
            }
            return None;
        }
        let Some(session) = &mut self.session else {
            return Some(effect);
        };
        let own = &session.subscriptions;
        match effect {
            Effect::Snapshot(id, message) if id == own.agents => {
                session.awaits_agents = false;
                self.agents_page(now, connection, &message);
            }
            Effect::Snapshot(id, message) if id == own.workspaces => {
                self.workspaces_page(now, connection, &message);
            }
            Effect::Snapshot(id, _) | Effect::Refused(id, _) if own.events.contains(&id) => {}
            Effect::Refused(id, failure) if id == own.agents => {
                session.awaits_agents = false;
                self.agents_failed(failure);
            }
            Effect::Refused(id, failure) if id == own.workspaces => {
                self.workspaces_failed(failure);
            }
            Effect::Update(id, message)
                if id == own.agents || id == own.workspaces || own.events.contains(&id) =>
            {
                self.update(&message);
            }
            Effect::Answer(id, answer) if session.projects == Some(id) => {
                session.projects = None;
                match answer {
                    Ok(message) => self.projects(now, connection, &message),
                    Err(failure) => self.workspaces_failed(failure),
                }
            }
            Effect::Answer(id, answer)
                if session.look.as_ref().is_some_and(|one| one.page == id) =>
            {
                let next = match answer {
                    Ok(message) => self.look_page(now, connection, &message),
                    Err(failure) => self.look_failed(failure),
                };
                self.heard_agents(now, connection, id, next);
            }
            Effect::Answer(id, answer)
                if session.agents.as_ref().and_then(|one| one.page) == Some(id) =>
            {
                match answer {
                    Ok(message) => self.agents_page(now, connection, &message),
                    Err(failure) => self.agents_failed(failure),
                }
            }
            Effect::Answer(id, answer)
                if session.workspaces.as_ref().and_then(|one| one.page) == Some(id) =>
            {
                match answer {
                    Ok(message) => self.workspaces_page(now, connection, &message),
                    Err(failure) => self.workspaces_failed(failure),
                }
            }
            Effect::Answer(id, answer) if session.old_pages.contains(&id) => {
                session.old_pages.retain(|page| *page != id);
                if let Err(failure) = answer {
                    self.shown.agents_progress = Progress::Failed(failure);
                    self.has_changed = true;
                }
                self.heard_agents(now, connection, id, None);
            }
            other => return Some(other),
        }
        None
    }

    fn start(&mut self, now: Moment, connection: &mut Connection) {
        let runs = self.session.is_some() || self.early.is_some();
        if !self.wanted || runs || connection.state() != &State::Connected {
            return;
        }
        let Some(can) = can(connection) else {
            return;
        };
        let mut events = |event| {
            let request = SessionEventsSetSubscriptionRequest {
                r#type: Default::default(),
                request_id: String::new(),
                events: vec![event],
                notifications: None,
            };
            connection.subscribe(now, request)
        };
        let events = [
            events(SessionEventSubscription::ProjectUpdate),
            events(SessionEventSubscription::ScriptStatusUpdate),
        ];
        if self.awaits_kept {
            let held = vec![];
            self.early = Some(Early { events, held });
            return;
        }
        self.session = Some(self.ask(now, connection, can, events));
    }

    fn ask(
        &mut self,
        now: Moment,
        connection: &mut Connection,
        can: Can,
        events: [SubscriptionId; 2],
    ) -> Session {
        let agents = connection.subscribe(
            now,
            ask_agents(can, self.places.agents.as_ref(), None, true),
        );
        let projects = can.list_projects.then(|| {
            let request = ProjectListRequestMessage {
                r#type: Default::default(),
                request_id: String::new(),
                sync: can.sync.then(|| sync(self.places.projects.as_ref())),
            };
            connection.ask(now, request)
        });
        let workspaces = connection.subscribe(
            now,
            ask_workspaces(can, self.places.workspaces.as_ref(), None),
        );
        self.shown.agents_progress = Progress::Loading;
        self.shown.workspaces_progress = Progress::Loading;
        self.has_changed = true;
        Session {
            can,
            subscriptions: Subscriptions {
                agents,
                workspaces,
                events,
            },
            agents: Some(Running {
                refresh: AgentsRefresh::default(),
                page: None,
            }),
            workspaces: Some(Running {
                refresh: WorkspacesRefresh::new(&self.shown.workspaces, !can.list_projects),
                page: None,
            }),
            look: None,
            awaits_agents: false,
            projects,
            old_pages: vec![],
            has_failed: false,
            is_complete: false,
        }
    }

    /// Ends what runs. What waited for it still counts, but there may be a gap before it.
    fn stop(&mut self, now: Moment, connection: &mut Connection) {
        if let Some(early) = self.early.take() {
            for id in early.events {
                connection.unsubscribe(now, id);
            }
            for change in early.held {
                self.shown.workspaces.apply(change);
            }
            self.has_changed = true;
        }
        self.end_session(now, connection);
        self.archiving_stopped(now, connection);
    }

    fn end_session(&mut self, now: Moment, connection: &mut Connection) {
        let Some(session) = self.session.take() else {
            return;
        };
        let own = session.subscriptions;
        for id in [own.agents, own.workspaces].into_iter().chain(own.events) {
            connection.unsubscribe(now, id);
        }
        for question in [
            session.projects,
            session.agents.as_ref().and_then(|one| one.page),
            session.look.as_ref().map(|one| one.page),
            session.workspaces.as_ref().and_then(|one| one.page),
        ]
        .into_iter()
        .flatten()
        .chain(session.old_pages)
        {
            connection.forget(question);
        }
        let agents = session.agents.map(|one| one.refresh);
        let looked = session.look.map(|one| one.refresh);
        for update in agents.into_iter().chain(looked).flat_map(|one| one.held) {
            self.apply_agent(update);
        }
        for change in session
            .workspaces
            .into_iter()
            .flat_map(|one| one.refresh.held)
        {
            self.shown.workspaces.apply(change);
        }
        self.shown.agents_progress = Progress::Waiting;
        self.shown.workspaces_progress = Progress::Waiting;
        self.has_changed = true;
    }

    fn agents_page(
        &mut self,
        now: Moment,
        connection: &mut Connection,
        message: &SessionOutboundMessage,
    ) {
        let SessionOutboundMessage::FetchAgentsResponse(answer) = message else {
            return;
        };
        let Some(session) = &mut self.session else {
            return;
        };
        let Some(running) = &mut session.agents else {
            return;
        };
        let info = &answer.payload.page_info;
        let next = info.next_cursor.as_deref().filter(|_| info.has_more);
        running.refresh.page(&answer.payload);
        running.page = next
            .map(|cursor| connection.ask(now, ask_agents(session.can, None, Some(cursor), false)));
        if running.page.is_some() {
            return;
        }
        if let Some(running) = session.agents.take() {
            self.take_agents(running.refresh);
            if let Some(session) = &mut self.session {
                self.keeping.is_whole |= session.finished_one();
            }
        }
    }

    /// Takes all agents that a refresh found.
    fn take_agents(&mut self, refresh: AgentsRefresh) {
        let ids = |agents: &Agents| -> HashSet<String> {
            agents.iter().map(|agent| agent.said.id.clone()).collect()
        };
        let before = ids(&self.known);
        let named = refresh.named();
        refresh.finish(&mut self.known, &mut self.places.agents);
        let after = ids(&self.known);
        let mut moved: HashSet<_> = before.symmetric_difference(&after).cloned().collect();
        moved.extend(self.sought.drain().filter(|id| !after.contains(id)));
        for id in moved {
            *self.versions.entry(id).or_default() += 1;
        }
        self.gone.extend(before.difference(&after).cloned());
        self.had_agents = true;
        for id in before.union(&after).chain(&named) {
            self.agent_changed(id);
        }
        self.shown.agents_progress = Progress::Ready;
        self.has_changed = true;
    }

    /// Takes a page of a look at all agents, and asks for the next one.
    fn look_page(
        &mut self,
        now: Moment,
        connection: &mut Connection,
        message: &SessionOutboundMessage,
    ) -> Option<QuestionId> {
        let session = self.session.as_mut()?;
        let mut look = session.look.take()?;
        if let SessionOutboundMessage::FetchAgentsResponse(answer) = message {
            look.refresh.page(&answer.payload);
            let info = &answer.payload.page_info;
            if let Some(cursor) = info.next_cursor.as_deref().filter(|_| info.has_more) {
                look.page = connection.ask(now, ask_agents(session.can, None, Some(cursor), false));
                let page = look.page;
                session.look = Some(look);
                return Some(page);
            }
        }
        self.take_agents(look.refresh);
        None
    }

    fn look_failed(&mut self, failure: Failure) -> Option<QuestionId> {
        let look = self.session.as_mut()?.look.take()?;
        for update in look.refresh.held {
            self.apply_agent(update);
        }
        self.shown.agents_progress = Progress::Failed(failure);
        self.has_changed = true;
        None
    }

    fn projects(
        &mut self,
        now: Moment,
        connection: &mut Connection,
        message: &SessionOutboundMessage,
    ) {
        if let SessionOutboundMessage::ProjectListResponse(answer) = message
            && let Some(running) = self
                .session
                .as_mut()
                .and_then(|one| one.workspaces.as_mut())
        {
            let early = running.refresh.projects(&answer.payload);
            if let Some(page) = early {
                self.workspaces_page(now, connection, &page);
            }
        }
    }

    fn workspaces_page(
        &mut self,
        now: Moment,
        connection: &mut Connection,
        message: &SessionOutboundMessage,
    ) {
        let SessionOutboundMessage::FetchWorkspacesResponse(answer) = message else {
            return;
        };
        let Some(session) = &mut self.session else {
            return;
        };
        let Some(running) = &mut session.workspaces else {
            return;
        };
        if !running.refresh.page(message, &answer.payload) {
            return;
        }
        let info = &answer.payload.page_info;
        let next = info.next_cursor.as_deref().filter(|_| info.has_more);
        let from = self.places.workspaces.as_ref();
        running.page =
            next.map(|cursor| connection.ask(now, ask_workspaces(session.can, from, Some(cursor))));
        if running.page.is_some() {
            return;
        }
        if let Some(running) = session.workspaces.take() {
            running
                .refresh
                .finish(&mut self.shown.workspaces, &mut self.places);
            self.had_workspaces = true;
            self.keeping.is_whole |= session.finished_one();
            self.shown.workspaces_progress = Progress::Ready;
            self.has_changed = true;
        }
    }

    fn agents_failed(&mut self, failure: Failure) {
        if let Some(session) = &mut self.session {
            session.has_failed = true;
            let held = session.agents.take().map(|one| one.refresh.held);
            for update in held.into_iter().flatten() {
                self.apply_agent(update);
            }
            self.shown.agents_progress = Progress::Failed(failure);
            self.has_changed = true;
        }
    }

    fn workspaces_failed(&mut self, failure: Failure) {
        if let Some(session) = &mut self.session
            && let Some(running) = session.workspaces.take()
        {
            session.has_failed = true;
            for change in running.refresh.held {
                self.shown.workspaces.apply(change);
            }
            self.shown.workspaces_progress = Progress::Failed(failure);
            self.has_changed = true;
        }
    }

    fn update(&mut self, message: &SessionOutboundMessage) {
        if let SessionOutboundMessage::AgentUpdate(update) = message {
            self.update_agent(update.payload.clone());
        } else if let Some(change) = change_of(message) {
            self.change(change);
        }
    }

    fn update_agent(&mut self, update: AgentUpdateMessagePayload) {
        let Some(session) = &mut self.session else {
            return;
        };
        if let Some(running) = &mut session.agents {
            return running.refresh.held.push(update);
        }
        if let Some(look) = &mut session.look {
            return look.refresh.held.push(update);
        }
        if session.is_complete {
            advance(&mut self.places.agents, Place::of_agent(&update));
        }
        self.apply_agent(update);
        self.has_changed = true;
    }

    fn change(&mut self, change: Change) {
        let Some(session) = &mut self.session else {
            return;
        };
        if let Some(running) = &mut session.workspaces {
            return running.refresh.held.push(change);
        }
        if session.is_complete {
            self.places.follow(&change);
        }
        self.shown.workspaces.apply(change);
        self.has_changed = true;
    }
}

fn change_of(message: &SessionOutboundMessage) -> Option<Change> {
    match message {
        SessionOutboundMessage::WorkspaceUpdate(update) => {
            Some(Change::Workspace(update.payload.clone()))
        }
        SessionOutboundMessage::ProjectUpdate(update) => {
            Some(Change::Project(update.payload.clone()))
        }
        SessionOutboundMessage::ScriptStatusUpdate(update) => {
            Some(Change::Scripts(update.payload.clone()))
        }
        _ => None,
    }
}

impl Session {
    /// Whether the refresh is complete now.
    fn finished_one(&mut self) -> bool {
        let is_complete = self.agents.is_none() && self.workspaces.is_none() && !self.has_failed;
        self.is_complete |= is_complete;
        is_complete
    }
}

/// Adds what is different. Copies share what did not change, so this only looks at where it is.
fn compare<T>(
    news: &mut DirectoryNews,
    kind: Kind,
    old: &BTreeMap<String, Arc<T>>,
    new: &BTreeMap<String, Arc<T>>,
    content: impl Fn(Arc<T>) -> Content,
) {
    if std::ptr::eq(old, new) {
        return;
    }
    for (id, one) in new {
        if !old.get(id).is_some_and(|old| Arc::ptr_eq(old, one)) {
            news.puts.push((kind, id.clone(), content(one.clone())));
        }
    }
    let gone = old.keys().filter(|id| !new.contains_key(*id));
    news.deletes.extend(gone.map(|id| (kind, id.clone())));
}

impl Places {
    /// Asks for everything of this kind the next time.
    pub(crate) fn forget(&mut self, kind: Kind) {
        match kind {
            Kind::Agent => self.agents = None,
            Kind::Workspace => self.workspaces = None,
            Kind::Project => self.projects = None,
            Kind::Chat | Kind::Places => {}
        }
    }

    #[cfg(test)]
    pub(crate) fn set_for_test(&mut self) {
        let place = || {
            Some(Place {
                generation: "g".into(),
                seq: 1,
            })
        };
        (self.agents, self.projects, self.workspaces) = (place(), place(), place());
    }

    fn follow(&mut self, change: &Change) {
        match change {
            Change::Workspace(update) => advance(&mut self.workspaces, Place::of_workspace(update)),
            Change::Project(update) => advance(&mut self.projects, Place::of_project(update)),
            Change::Scripts(_) => {}
        }
    }
}

fn sync(place: Option<&Place>) -> FetchAgentsRequestMessageSync {
    FetchAgentsRequestMessageSync {
        generation: place.map(|place| place.generation.clone()),
        after_seq: place.map(|place| place.seq),
    }
}

fn ask_agents(can: Can, from: Option<&Place>, cursor: Option<&str>, subscribes: bool) -> Question {
    FetchAgentsRequestMessage {
        r#type: Default::default(),
        request_id: String::new(),
        scope: Some(FetchAgentsRequestMessageScope::Active),
        include_background: can.background.then_some(true),
        filter: None,
        order: None,
        sort: Some(vec![FetchAgentsRequestMessageSortItem {
            key: FetchAgentsRequestMessageSortItemKey::UpdatedAt,
            direction: FetchAgentsRequestMessageSortItemDirection::Desc,
        }]),
        page: Some(FetchAgentsRequestMessagePage {
            limit: PAGE,
            cursor: cursor.map(Into::into),
        }),
        subscribe: subscribes.then_some(FetchAgentsRequestMessageSubscribe {
            subscription_id: None,
        }),
        sync: (can.sync && cursor.is_none()).then(|| sync(from)),
    }
    .into()
}

/// Unlike for agents, every page has to say from where on the changes count.
fn ask_workspaces(can: Can, from: Option<&Place>, cursor: Option<&str>) -> Question {
    FetchWorkspacesRequestMessage {
        r#type: Default::default(),
        request_id: String::new(),
        include_background: can.background.then_some(true),
        filter: None,
        sort: Some(vec![FetchWorkspacesRequestMessageSortItem {
            key: FetchWorkspacesRequestMessageSortItemKey::ActivityAt,
            direction: FetchWorkspacesRequestMessageSortItemDirection::Desc,
        }]),
        page: Some(FetchWorkspacesRequestMessagePage {
            limit: PAGE,
            cursor: cursor.map(Into::into),
        }),
        subscribe: cursor
            .is_none()
            .then_some(FetchWorkspacesRequestMessageSubscribe {
                subscription_id: None,
            }),
        sync: can.sync.then(|| sync(from)),
    }
    .into()
}
