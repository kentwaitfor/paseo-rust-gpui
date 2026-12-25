//! Lists that clients keep a copy of, and conversations that they follow.
//!
//! These are answered by the connection itself, between two updates. So the answer has everything
//! that was told before it, and what comes after it is news to the client.

use std::collections::{BTreeSet, HashMap, HashSet};

use paseo_core::agents::{Reach, Status, Visibility};
use paseo_core::copies::{Tracked, Update, Whole};
use paseo_core::workspaces::ProjectKind;
use paseo_protocol::{
    AgentQueueSyncRequestMessage, AgentQueueSyncResponseMessage,
    AgentQueueSyncResponseMessagePayload, AgentQueueSyncResponseMessagePayloadDelta,
    AgentQueueSyncResponseMessagePayloadSnapshot,
    AgentQueueSyncResponseMessagePayloadSnapshotItemsItem,
    AgentQueueSyncResponseMessagePayloadSnapshotMeta, AgentQueueUpdateMessage,
    AgentQueueUpdateMessagePayload, CreationSnapshotKind, CreationSnapshotWorkspace,
    CreationSubscribeRequest, CreationSubscribeRequestKind, CreationSubscribeResponse,
    CreationSubscribeResponsePayload, DaemonClientsListRequest, DaemonClientsListResponse,
    DaemonClientsListResponsePayload, FetchAgentsRequestMessage, FetchAgentsRequestMessageScope,
    FetchAgentsRequestMessageSync, FetchAgentsResponseMessage, FetchAgentsResponseMessagePayload,
    FetchAgentsResponseMessagePayloadEntriesItem, FetchAgentsResponseMessagePayloadPageInfo,
    FetchWorkspacesRequestMessage, FetchWorkspacesResponseMessage,
    FetchWorkspacesResponseMessagePayload, FetchWorkspacesResponseMessagePayloadPageInfo,
    ProjectListRequestMessage, ProjectListResponseMessage, ProjectListResponseMessagePayload,
    ProjectListResponseMessagePayloadSync, ProjectListResponseMessagePayloadSyncMode,
    ProjectListResponseMessagePayloadSyncReason, ProjectListResponseMessagePayloadSyncRemovalsItem,
    SessionOutboundMessage, SetAgentTimelineSubscriptionRequestMessage,
    SetAgentTimelineSubscriptionResponseMessage,
    SetAgentTimelineSubscriptionResponseMessagePayload, SubscriptionReleaseRequest,
    SubscriptionReleaseResponse, SubscriptionReleaseResponsePayload, SyncResponseMeta,
    SyncResponseMetaMode, SyncResponseMetaReason, TimelineFreshness, VersionedRemoval,
    WorkspaceProjectDescriptorPayload, WorkspaceProjectDescriptorPayloadProjectKind,
};
use tokio::sync::Mutex;
use uuid::Uuid;

use super::agent_requests::ListError;
use super::outbox::{Outbox, WantedAgents};
use super::{
    Daemon, agent_requests, describe, describe_agent, queue_requests, requests, subscription_id,
};
use crate::adapters::storage::Listed;
use crate::agents::AgentError;
use crate::workspaces::Filter;

/// A request that the connection answers itself.
pub enum List {
    Agents(Box<FetchAgentsRequestMessage>),
    Workspaces(Box<FetchWorkspacesRequestMessage>),
    Projects(Box<ProjectListRequestMessage>),
    Queue(Box<AgentQueueSyncRequestMessage>),
    Timelines(Box<SetAgentTimelineSubscriptionRequestMessage>),
    Creation(Box<CreationSubscribeRequest>),
    Clients(Box<DaemonClientsListRequest>),
    /// Waits its turn too, so that it never comes before the subscription it ends.
    Release(Box<SubscriptionReleaseRequest>),
}

type Agent = FetchAgentsResponseMessagePayloadEntriesItem;
type Workspace = CreationSnapshotWorkspace;
type Project = WorkspaceProjectDescriptorPayload;
type Meta = ProjectListResponseMessagePayloadSync;

/// The numbered lists. All clients share one count.
pub struct Lists {
    /// Its name, which is another one after a restart.
    count: String,
    agents: Mutex<Tracked<Agent>>,
    workspaces: Mutex<Tracked<Workspace>>,
    projects: Mutex<Tracked<Project>>,
    /// Only the queues that somebody asked for, by agent.
    queues: Mutex<HashMap<String, Tracked<Waiting>>>,
}

/// An entry in a queue's list. The hold has a number too, so that a client hears about it.
#[derive(Debug, Clone, PartialEq)]
enum Waiting {
    Message(Box<Listed>),
    Held(bool),
}

/// An update to a queue. The first number is the one before it.
pub struct QueueNews(u64, Update<Waiting>);

impl Default for Lists {
    fn default() -> Self {
        Self {
            count: Uuid::new_v4().to_string(),
            agents: Mutex::default(),
            workspaces: Mutex::default(),
            projects: Mutex::default(),
            queues: Mutex::default(),
        }
    }
}

impl Lists {
    /// A client that sees more has a longer list, so its numbers mean nothing for the shorter one.
    pub fn count(&self, reach: Reach) -> String {
        let count = &self.count;
        match reach {
            Reach::Nothing => count.clone(),
            Reach::Workspaces => format!("{count}:background-workspaces"),
            Reach::Everything => format!("{count}:background"),
        }
    }

    fn after(&self, sync: &FetchAgentsRequestMessageSync, reach: Reach) -> Result<u64, Whole> {
        let count = sync.generation.as_ref().ok_or(Whole::New)?;
        if *count != self.count(reach) {
            return Err(Whole::OtherCount);
        }
        let after = sync.after_seq.ok_or(Whole::New)?;
        u64::try_from(after).map_err(|_| Whole::TooOld)
    }

    fn meta<T>(&self, update: &Update<T>, reach: Reach) -> Meta {
        type Reason = ProjectListResponseMessagePayloadSyncReason;
        Meta {
            generation: self.count(reach),
            head_seq: number(update.last),
            mode: match update.whole {
                Some(_) => ProjectListResponseMessagePayloadSyncMode::Snapshot,
                None => ProjectListResponseMessagePayloadSyncMode::Changes,
            },
            reason: update.whole.map(|why| match why {
                Whole::New => Reason::NoCursor,
                Whole::OtherCount => Reason::GenerationChanged,
                Whole::TooOld => Reason::CursorExpired,
            }),
            removals: update
                .removed
                .iter()
                .map(
                    |(seq, id)| ProjectListResponseMessagePayloadSyncRemovalsItem {
                        id: id.clone(),
                        seq: number(*seq),
                    },
                )
                .collect(),
        }
    }

    /// An agent as it is now, and the number of its last change. `None` if the list does not have
    /// it any more.
    ///
    /// The list is locked while the agent is read, so that an older state never gets a newer
    /// number.
    pub async fn agent(&self, daemon: &Daemon, id: &str) -> (Option<Agent>, i64) {
        let mut agents = self.agents.lock().await;
        if let Ok(agent) = daemon.agents.get(id).await
            && agent_requests::fits(daemon, None, &agent)
            && daemon.workspaces.has(agent.workspace_id.as_deref()).await
        {
            let entry = agent_requests::entry(daemon, &agent).await;
            let seq = agents.set(id, entry.clone());
            return (Some(entry), number(seq));
        }
        (None, number(agents.remove(id)))
    }

    /// The same for a workspace.
    pub async fn workspace(&self, daemon: &Daemon, id: &str) -> (Option<Workspace>, i64) {
        let mut workspaces = self.workspaces.lock().await;
        let entry = daemon.workspaces.find(id).await;
        let Some(entry) = entry.filter(|entry| entry.active) else {
            return (None, number(workspaces.remove(id)));
        };
        let workspace = describe::listed(entry, &daemon.agents.all(true).await);
        let seq = workspaces.set(id, workspace.clone());
        (Some(workspace), number(seq))
    }

    /// The same for a project.
    pub async fn project(&self, daemon: &Daemon, id: &str) -> (Option<Project>, i64) {
        let mut projects = self.projects.lock().await;
        let Some(found) = daemon.workspaces.project(id).await else {
            return (None, number(projects.remove(id)));
        };
        let described = project(&found);
        let seq = projects.set(id, described.clone());
        (Some(described), number(seq))
    }

    /// What changed in an agent's queue after a number, or all of it.
    async fn queue(
        &self,
        daemon: &Daemon,
        agent: &str,
        after: Result<u64, Whole>,
    ) -> Result<Update<Waiting>, AgentError> {
        let mut queues = self.queues.lock().await;
        let waiting = daemon.agents.waiting(agent).await?;
        let held = Waiting::Held(waiting.iter().any(|message| message.held));
        let messages = waiting.into_iter().map(|message| {
            (
                format!("item:{}", message.id),
                Waiting::Message(Box::new(message)),
            )
        });
        let queue = queues.entry(agent.to_owned()).or_default();
        queue.set_all(std::iter::once(("meta".to_owned(), held)).chain(messages));
        Ok(queue.read(after))
    }

    /// What a client that follows a queue did not hear yet, if there is something.
    pub async fn queue_news(&self, daemon: &Daemon, agent: &str, told: u64) -> Option<QueueNews> {
        let update = self.queue(daemon, agent, Ok(told)).await.ok()?;
        (update.last > told).then_some(QueueNews(told, update))
    }

    pub fn queue_message(
        &self,
        news: QueueNews,
        subscription: &str,
    ) -> (u64, SessionOutboundMessage) {
        let QueueNews(before, update) = news;
        let last = update.last;
        let payload = AgentQueueUpdateMessagePayload {
            subscription_id: Some(subscription.to_owned()),
            epoch: self.count.clone(),
            prev_seq: number(before),
            seq: number(last),
            event: delta(update),
        };
        let message = AgentQueueUpdateMessage {
            r#type: Default::default(),
            payload,
        };
        (
            last,
            SessionOutboundMessage::AgentQueueUpdate(Box::new(message)),
        )
    }
}

fn number(seq: u64) -> i64 {
    // Counts stay far below the largest number.
    i64::try_from(seq).unwrap_or(i64::MAX)
}

impl List {
    /// The id that the client gives its subscription to a directory.
    pub fn named(&self) -> Option<&str> {
        match self {
            Self::Agents(request) => request.subscribe.as_ref()?.subscription_id.as_deref(),
            Self::Workspaces(request) => request.subscribe.as_ref()?.subscription_id.as_deref(),
            _ => None,
        }
    }
}

/// Answers, and starts what the client wants to follow.
pub async fn answer(
    daemon: &Daemon,
    list: List,
    outbox: &Outbox,
) -> Result<SessionOutboundMessage, ListError> {
    match list {
        List::Agents(request) => {
            let wanted = request.subscribe.as_ref();
            let id = wanted.map(|wanted| subscription_id::new(wanted.subscription_id.as_deref()));
            let reach = agent_requests::reach(&request, outbox.form);
            let count = request.sync.as_ref();
            let count = count.map(|_| daemon.lists.count(reach));
            let filter = request.filter.clone();
            let (answered, held) = match request.sync.clone() {
                Some(sync) => {
                    let (payload, held) =
                        agents(daemon, *request, id.clone(), reach, &sync).await?;
                    (payload, Some(held))
                }
                None => {
                    let page = request.page.as_ref();
                    let later = page.is_some_and(|page| page.cursor.is_some());
                    let payload =
                        agent_requests::list(daemon, *request, id.clone(), outbox.form).await?;
                    let whole = !later && !payload.page_info.has_more;
                    let entries = payload.entries.iter();
                    let held = whole.then(|| entries.map(|one| one.agent.id.clone()).collect());
                    (payload, held)
                }
            };
            if let Some(subscription) = id {
                outbox.follow_agents(WantedAgents {
                    subscription,
                    reach,
                    count,
                    filter,
                    held,
                });
            }
            let message = FetchAgentsResponseMessage {
                r#type: Default::default(),
                payload: answered,
            };
            Ok(SessionOutboundMessage::FetchAgentsResponse(Box::new(
                message,
            )))
        }
        List::Workspaces(request) => {
            let wanted = request.subscribe.as_ref();
            let id = wanted.map(|wanted| subscription_id::new(wanted.subscription_id.as_deref()));
            let filter = requests::wanted(daemon, &request, outbox);
            let count = request.sync.as_ref();
            let count = count.map(|_| daemon.lists.count(reach(&filter)));
            let (found, held) = match request.sync.clone() {
                Some(sync) => workspaces(daemon, *request, id.clone(), &filter, &sync).await?,
                None => {
                    let found =
                        requests::fetch_workspaces(daemon, *request, id.clone(), outbox).await?;
                    let entries = found.payload.entries.iter();
                    let held = entries.map(|workspace| workspace.id.clone()).collect();
                    (found, held)
                }
            };
            if let Some(id) = id {
                outbox.follow_workspaces(id, filter, count, held);
            }
            Ok(SessionOutboundMessage::FetchWorkspacesResponse(Box::new(
                found,
            )))
        }
        List::Projects(request) => Ok(projects(daemon, *request).await),
        List::Queue(request) => Ok(queue(daemon, *request, outbox).await),
        List::Timelines(request) => Ok(timelines(daemon, *request, outbox).await),
        List::Creation(request) => Ok(creation(daemon, *request, outbox).await),
        List::Clients(request) => {
            let programs = request.include_internal == Some(true);
            let follows = request.observe == Some(true);
            let id = follows.then(|| Uuid::new_v4().to_string());
            if let Some(id) = &id {
                outbox.follow_clients(id.clone(), programs);
            }
            let response = DaemonClientsListResponse {
                r#type: Default::default(),
                payload: DaemonClientsListResponsePayload {
                    request_id: request.request_id,
                    subscription_id: id,
                    sessions: outbox.clients(daemon, programs),
                },
            };
            let response = Box::new(response);
            Ok(SessionOutboundMessage::DaemonClientsListResponse(response))
        }
        List::Release(request) => {
            outbox.release(&request.subscription_id);
            Ok(SessionOutboundMessage::SubscriptionReleaseResponse(
                Box::new(SubscriptionReleaseResponse {
                    r#type: Default::default(),
                    payload: SubscriptionReleaseResponsePayload {
                        request_id: request.request_id,
                        subscription_id: request.subscription_id,
                    },
                }),
            ))
        }
    }
}

/// How far a creation came, for a client that lost the answer to it.
async fn creation(
    daemon: &Daemon,
    request: CreationSubscribeRequest,
    outbox: &Outbox,
) -> SessionOutboundMessage {
    let kind = match request.kind {
        CreationSubscribeRequestKind::Workspace => CreationSnapshotKind::Workspace,
        CreationSubscribeRequestKind::Agent => CreationSnapshotKind::Agent,
    };
    let key = request.idempotency_key;
    let found = daemon.creations.find(daemon.makers(), kind, &key).await;
    let (snapshot, error) = match found {
        Ok(snapshot) => (snapshot, None),
        Err(error) => (None, Some(error.to_string())),
    };
    let wanted = error.is_none() && request.subscribe != Some(false);
    let subscription_id = wanted.then(|| Uuid::new_v4().to_string());
    if let Some(id) = &subscription_id {
        outbox.follow_creation(id.clone(), kind, key);
    }
    let payload = CreationSubscribeResponsePayload {
        request_id: request.request_id,
        subscription_id,
        snapshot,
        error,
    };
    SessionOutboundMessage::CreationSubscribeResponse(Box::new(CreationSubscribeResponse {
        r#type: Default::default(),
        payload,
    }))
}

/// Returns the ids of all agents that the client has then, too.
async fn agents(
    daemon: &Daemon,
    request: FetchAgentsRequestMessage,
    subscription: Option<String>,
    reach: Reach,
    sync: &FetchAgentsRequestMessageSync,
) -> Result<(FetchAgentsResponseMessagePayload, HashSet<String>), ListError> {
    if request.scope != Some(FetchAgentsRequestMessageScope::Active) || request.filter.is_some() {
        let need = "Sequenced agent directory reads require scope=active and no filter.";
        return Err(ListError::Invalid(need));
    }
    let lists = &daemon.lists;
    let mut tracked = lists.agents.lock().await;
    let hidden = daemon.workspaces.hidden().await;
    let seen = |entry: &Agent| {
        let workspace = entry.agent.workspace_id.as_ref();
        let visibility = match entry.agent.background {
            Some(true) => Visibility::Background,
            _ => Visibility::Shown,
        };
        reach.has(visibility, workspace.is_some_and(|id| hidden.contains(id)))
    };
    let mut held = HashSet::new();
    let mut entries = vec![];
    for agent in agent_requests::active(daemon, daemon.agents.all(false).await).await {
        let entry = agent_requests::entry(daemon, &agent).await;
        if seen(&entry) {
            held.insert(agent.id.clone());
        }
        entries.push((agent.id, entry));
    }
    tracked.set_all(entries);
    let update = tracked.read(lists.after(sync, reach));
    drop(tracked);
    let meta = lists.meta(&update, reach);
    let entries = update.entries.into_iter();
    let entries = entries.filter(|(_, entry)| seen(entry));
    let entries = entries.map(|(seq, mut entry)| {
        entry.sync_seq = Some(number(seq));
        entry
    });
    let payload = FetchAgentsResponseMessagePayload {
        request_id: request.request_id,
        subscription_id: subscription.map(Some),
        entries: entries.collect(),
        page_info: FetchAgentsResponseMessagePayloadPageInfo {
            next_cursor: None,
            prev_cursor: None,
            has_more: false,
            total_count: None,
        },
        sync: Some(meta),
    };
    Ok((payload, held))
}

/// How far a list of workspaces goes. Every client knows background workspaces.
fn reach(filter: &Filter) -> Reach {
    match filter.background {
        true => Reach::Everything,
        false => Reach::Nothing,
    }
}

/// Returns the ids of all workspaces that the client has then, too.
async fn workspaces(
    daemon: &Daemon,
    request: FetchWorkspacesRequestMessage,
    subscription: Option<String>,
    filter: &Filter,
    sync: &FetchAgentsRequestMessageSync,
) -> Result<(FetchWorkspacesResponseMessage, HashSet<String>), ListError> {
    if request.filter.is_some() {
        let need = "Sequenced workspace directory reads do not support filters.";
        return Err(ListError::Invalid(need));
    }
    let lists = &daemon.lists;
    let mut tracked = lists.workspaces.lock().await;
    let everything = Filter {
        background: true,
        ..Filter::default()
    };
    let found = daemon.workspaces.list(&everything).await;
    let shown = found.iter().map(|entry| entry.workspace.clone());
    daemon.workspaces.look_at(shown.collect());
    let agents = daemon.agents.all(true).await;
    let held = found.iter().filter(|entry| filter.fits(entry));
    let held = held
        .map(|entry| entry.workspace.workspace_id.clone())
        .collect();
    let found = found.into_iter().map(|entry| {
        let workspace = describe::listed(entry, &agents);
        (workspace.id.clone(), workspace)
    });
    tracked.set_all(found);
    let update = tracked.read(lists.after(sync, reach(filter)));
    drop(tracked);
    let meta = lists.meta(&update, reach(filter));
    let entries = update.entries.into_iter().map(|(seq, mut workspace)| {
        workspace.sync_seq = Some(number(seq));
        workspace
    });
    let shown = entries.filter(|workspace| filter.background || workspace.background != Some(true));
    let found = FetchWorkspacesResponseMessage {
        r#type: Default::default(),
        payload: FetchWorkspacesResponseMessagePayload {
            request_id: request.request_id,
            subscription_id: subscription.map(Some),
            entries: shown.collect(),
            empty_projects: Some(vec![]),
            page_info: FetchWorkspacesResponseMessagePayloadPageInfo {
                next_cursor: None,
                prev_cursor: None,
                has_more: false,
                total_count: None,
            },
            sync: Some(meta),
        },
    };
    Ok((found, held))
}

async fn projects(daemon: &Daemon, request: ProjectListRequestMessage) -> SessionOutboundMessage {
    let lists = &daemon.lists;
    let mut tracked = lists.projects.lock().await;
    let found = daemon.workspaces.projects().await;
    let found: Vec<_> = found.iter().map(project).collect();
    let (projects, sync) = match request.sync {
        None => (found, None),
        Some(sync) => {
            tracked.set_all(
                found
                    .into_iter()
                    .map(|project| (project.project_id.clone(), project)),
            );
            let update = tracked.read(lists.after(&sync, Reach::Nothing));
            let meta = lists.meta(&update, Reach::Nothing);
            let projects = update.entries.into_iter().map(|(seq, mut project)| {
                project.sync_seq = Some(number(seq));
                project
            });
            (projects.collect(), Some(meta))
        }
    };
    SessionOutboundMessage::ProjectListResponse(Box::new(ProjectListResponseMessage {
        r#type: Default::default(),
        payload: ProjectListResponseMessagePayload {
            request_id: request.request_id,
            projects,
            sync,
        },
    }))
}

async fn queue(
    daemon: &Daemon,
    request: AgentQueueSyncRequestMessage,
    outbox: &Outbox,
) -> SessionOutboundMessage {
    let lists = &daemon.lists;
    let after = match &request.sync {
        None => Err(Whole::New),
        Some(cursor) if cursor.epoch != lists.count => Err(Whole::OtherCount),
        Some(cursor) => u64::try_from(cursor.after_seq).map_err(|_| Whole::TooOld),
    };
    let agent = request.args.agent_id;
    let mut payload = AgentQueueSyncResponseMessagePayload {
        request_id: request.request_id,
        subscription_id: None,
        sync: None,
        snapshot: None,
        delta: None,
        error: None,
    };
    let wanted = request.subscribe.as_ref();
    let named = wanted.and_then(|wanted| wanted.subscription_id.as_deref());
    let update = lists.queue(daemon, &agent, after).await;
    let update = update.map_err(|error| match error {
        AgentError::NotFound(id) => format!("Unknown agent '{id}'"),
        error => error.to_string(),
    });
    // As in Paseo, an unknown agent is the first thing to complain about.
    let update = update.and_then(|update| match subscription_id::allow(outbox.form, named) {
        Ok(()) => Ok(update),
        Err(refusal) => Err(refusal.to_string()),
    });
    match update {
        Err(error) => payload.error = Some(error),
        Ok(update) => {
            let id = wanted.map(|wanted| subscription_id::new(wanted.subscription_id.as_deref()));
            if let Some(id) = &id {
                outbox.follow_queue(id.clone(), agent, update.last);
            }
            payload.subscription_id = id;
            payload.sync = Some(SyncResponseMeta {
                mode: match update.whole {
                    Some(_) => SyncResponseMetaMode::Snapshot,
                    None => SyncResponseMetaMode::Changes,
                },
                epoch: lists.count.clone(),
                head_seq: number(update.last),
                start_seq: None,
                has_older: None,
                has_newer: None,
                reason: update.whole.map(|why| match why {
                    Whole::New => SyncResponseMetaReason::NoCursor,
                    Whole::OtherCount => SyncResponseMetaReason::EpochChanged,
                    Whole::TooOld => SyncResponseMetaReason::CursorExpired,
                }),
            });
            let whole = update.whole.is_some();
            let delta = delta(update);
            if whole {
                let held = delta.meta.as_ref().is_some_and(|meta| meta.held);
                payload.snapshot = Some(AgentQueueSyncResponseMessagePayloadSnapshot {
                    items: delta.upserts,
                    meta: AgentQueueSyncResponseMessagePayloadSnapshotMeta { held },
                });
            } else {
                payload.delta = Some(delta);
            }
        }
    }
    SessionOutboundMessage::AgentQueueSyncResponse(Box::new(AgentQueueSyncResponseMessage {
        r#type: Default::default(),
        payload,
    }))
}

fn delta(update: Update<Waiting>) -> AgentQueueSyncResponseMessagePayloadDelta {
    let mut meta = None;
    let mut upserts = vec![];
    for (seq, entry) in update.entries {
        match entry {
            Waiting::Held(held) => {
                meta = Some(AgentQueueSyncResponseMessagePayloadSnapshotMeta { held });
            }
            Waiting::Message(message) => {
                upserts.push(AgentQueueSyncResponseMessagePayloadSnapshotItemsItem {
                    seq: number(seq),
                    value: queue_requests::waiting(*message),
                });
            }
        }
    }
    let removals = update.removed.into_iter().filter_map(|(seq, id)| {
        Some(VersionedRemoval {
            id: id.strip_prefix("item:")?.to_owned(),
            seq: number(seq),
        })
    });
    AgentQueueSyncResponseMessagePayloadDelta {
        upserts,
        removals: removals.collect(),
        meta,
    }
}

/// Follows conversations. A client that says how far it got also hears where it is up to date.
async fn timelines(
    daemon: &Daemon,
    request: SetAgentTimelineSubscriptionRequestMessage,
    outbox: &Outbox,
) -> SessionOutboundMessage {
    let ids: BTreeSet<String> = request.agent_ids.into_iter().collect();
    let subscription = Uuid::new_v4().to_string();
    // This comes first. A row that is added during the comparison then reaches the client too.
    outbox.follow_timelines(subscription.clone(), ids.iter().cloned().collect());
    let mut payload = SetAgentTimelineSubscriptionResponseMessagePayload {
        subscription_id: Some(subscription),
        agent_ids: ids.iter().cloned().collect(),
        request_id: request.request_id,
        timelines: None,
        agents: None,
    };
    if let Some(cursors) = request.cursors {
        let timelines = payload.timelines.get_or_insert_default();
        let agents = payload.agents.get_or_insert_default();
        for id in ids {
            let Some(cursor) = cursors.get(&id) else {
                continue;
            };
            let current = daemon.agents.look(&id, |agent, history| {
                let last = number(history.next_seq() - 1);
                let current =
                    (&cursor.epoch, cursor.seq) == (&history.epoch_for(outbox.form.rewinds), last);
                // As in Paseo, a closed agent is not compared, so the client reads it again.
                let open = agent.status() != Status::Closed;
                (open && current).then(|| describe_agent::agent(agent))
            });
            let freshness = match current.await {
                Ok(Some(agent)) => {
                    agents.insert(id.clone(), agent);
                    TimelineFreshness::Current
                }
                _ => TimelineFreshness::Behind,
            };
            timelines.insert(id, freshness);
        }
    }
    let answer = SetAgentTimelineSubscriptionResponseMessage {
        r#type: Default::default(),
        payload,
    };
    SessionOutboundMessage::AgentTimelineSetSubscriptionResponse(Box::new(answer))
}

/// A project in a list.
pub fn project(project: &paseo_core::workspaces::Project) -> Project {
    Project {
        project_id: project.project_id.clone(),
        project_key: project.project_key.clone(),
        project_display_name: project.name().into(),
        project_custom_name: Some(project.custom_name.clone()),
        project_custom_icon_revision: Some(project.custom_icon_revision.clone()),
        // Looking for a picture in the project's files comes later.
        project_icon_revision: None,
        project_root_path: project.root_path.clone(),
        project_kind: match project.kind {
            ProjectKind::Git => WorkspaceProjectDescriptorPayloadProjectKind::Git,
            ProjectKind::NonGit => WorkspaceProjectDescriptorPayloadProjectKind::NonGit,
        },
        sync_seq: None,
    }
}

#[cfg(test)]
pub(super) mod tests {
    use std::sync::Arc;

    use paseo_core::agents::{Plan, Reason};
    use paseo_core::workspaces::{Wishes, Workspace};
    use paseo_protocol::SessionInboundMessage as Request;
    use serde_json::{Value, json};

    use super::super::outbox::{Inbox, Outgoing};
    use super::super::provider_requests::Form;
    use super::super::sessions::Session;
    use super::super::workspace_requests::remove_project;
    use super::super::{Creations, ServerIdentity};
    use super::super::{Screens, Sessions};
    use super::*;
    use crate::adapters::files::TestFolder;
    use crate::adapters::mock::Mock;
    use crate::adapters::storage::Storage;
    use crate::agents::{Agents, When};
    use crate::catalogs::{Catalogs, Known, Providers};
    use crate::config::{Password, Settings};
    use crate::connections::provider_requests::{self, Old};
    use crate::installations::Installations;
    use crate::lifecycle::Stopping;
    use crate::passwords::Passwords;
    use crate::providers::Provider;
    use crate::updates::Notice;
    use crate::updates::Updates;
    use crate::workspaces::Directory;

    /// Keeps the test provider busy.
    const HOLD: &str = "hold a running shell tool call for 60000ms";

    pub async fn daemon(folder: &TestFolder) -> Daemon {
        let updates = Arc::new(Updates::default());
        let mock: Arc<dyn Provider> = Arc::new(Mock::default());
        let storage = Storage::open(&folder.0).unwrap();
        let agents = Agents::load(
            Arc::new(Catalogs::new(
                Known::new(Providers::from([("mock".to_owned(), mock)])),
                "/".into(),
                Arc::clone(&updates),
            )),
            storage,
            Arc::clone(&updates),
        );
        let home = folder.0.clone();
        let workspaces = Directory::load(&folder.0, "s".into(), home, Arc::clone(&updates));
        let agents = Arc::new(agents.await.unwrap());
        Daemon {
            followers: agents.tell_followers("s".into()).await.unwrap(),
            identity: ServerIdentity {
                server_id: "s".into(),
                host_name: "h".into(),
                machine_kind: None,
                desktop: false,
                started_at: String::new(),
            },
            passwords: Passwords::new(Password::None).unwrap(),
            agent_keys: Arc::default(),
            origins: Vec::new(),
            settings: Settings::default(),
            providers: Box::new(|_| Ok(Known::new(Providers::new()))),
            workspaces: workspaces.unwrap(),
            agents,
            installations: Installations::default(),
            creations: Creations::new(folder.0.join("creations"), Arc::default()),
            lists: Lists::default(),
            updates,
            screens: Screens::default(),
            sessions: Sessions::new(Arc::default()),
            listen: String::new(),
            stopping: Stopping::new(),
        }
    }

    struct Client {
        outbox: Outbox,
        inbox: Inbox,
    }

    impl Client {
        fn new(daemon: &Daemon) -> Self {
            let (outbox, inbox) = Outbox::new(&daemon.updates, Session::of("c"), Form::default());
            Self { outbox, inbox }
        }

        /// Sends a request and takes everything up to its answer.
        async fn ask(&mut self, daemon: &Daemon, request: Value) -> Value {
            let request = serde_json::from_value(request).unwrap();
            let left = requests::subscribe(request, "", &self.outbox).await;
            assert!(left.is_none());
            loop {
                match self.inbox.queue.recv().await.unwrap() {
                    Outgoing::Update(update) => {
                        self.outbox.messages(&update, daemon).await;
                    }
                    Outgoing::List(list, _) => {
                        let answered = answer(daemon, *list, &self.outbox).await.unwrap();
                        let answered = serde_json::to_value(answered).unwrap();
                        return answered["payload"].clone();
                    }
                    Outgoing::Text(_) | Outgoing::Bytes(..) => panic!("not a list"),
                }
            }
        }

        /// The messages about what changed since.
        async fn hear(&mut self, daemon: &Daemon) -> Vec<Value> {
            let mut heard = vec![];
            while let Ok(Outgoing::Update(update)) = self.inbox.queue.try_recv() {
                for frame in self.outbox.messages(&update, daemon).await {
                    heard.push(serde_json::to_value(frame).unwrap()["message"].clone());
                }
            }
            heard
        }
    }

    async fn agent(daemon: &Daemon, folder: &TestFolder, id: &str) {
        let cwd = folder.0.to_string_lossy().into_owned();
        let workspace = daemon.workspaces.open(&cwd).await.unwrap().workspace;
        agent_in(daemon, cwd, workspace, id).await;
    }

    async fn agent_in(daemon: &Daemon, cwd: String, workspace: Workspace, id: &str) {
        let plan = Plan {
            id: id.into(),
            provider: "mock".into(),
            cwd,
            workspace_id: Some(workspace.workspace_id),
            ..Plan::default()
        };
        daemon.agents.create(plan).await.unwrap();
        daemon.agents.announce(id).await.unwrap();
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn a_client_that_comes_back_gets_only_the_agents_that_changed() {
        let folder = TestFolder::new();
        let daemon = daemon(&folder).await;
        agent(&daemon, &folder, "a").await;
        agent(&daemon, &folder, "b").await;
        let mut client = Client::new(&daemon);
        let ask = |sync: Value| {
            json!({ "type": "fetch_agents_request", "requestId": "r", "scope": "active",
                "subscribe": {}, "sync": sync })
        };
        let first = client.ask(&daemon, ask(json!({}))).await;
        assert_eq!(first["sync"]["mode"], "snapshot");
        assert_eq!(first["entries"].as_array().unwrap().len(), 2);

        daemon
            .agents
            .send("a", HOLD, None, When::Now)
            .await
            .unwrap();
        let heard = client.hear(&daemon).await;
        let last = &heard.last().unwrap()["payload"];
        assert_eq!(last["generation"], first["sync"]["generation"]);
        assert!(last["seq"].as_i64() > first["sync"]["headSeq"].as_i64());

        let place = json!({ "generation": first["sync"]["generation"],
            "afterSeq": first["sync"]["headSeq"] });
        let next = Client::new(&daemon).ask(&daemon, ask(place)).await;
        assert_eq!(next["sync"]["mode"], "changes");
        let changed = next["entries"].as_array().unwrap();
        assert_eq!(
            (changed.len(), &changed[0]["agent"]["id"]),
            (1, &json!("a"))
        );

        let old = json!({ "generation": "before the restart", "afterSeq": 1 });
        let again = client.ask(&daemon, ask(old)).await;
        assert_eq!(again["sync"]["reason"], "generation_changed");
        assert_eq!(again["entries"].as_array().unwrap().len(), 2);
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn agents_in_background_workspaces_only_show_when_asked_for() {
        let folder = TestFolder::new();
        let daemon = daemon(&folder).await;
        let cwd = folder.0.to_string_lossy().into_owned();
        let wishes = Wishes {
            background: Some(true),
            ..Wishes::default()
        };
        let workspace = daemon.workspaces.create(&cwd, wishes).await.unwrap();
        for (sync, all) in [(true, false), (true, true), (false, false), (false, true)] {
            let id = format!("agent-{sync}-{all}");
            let mut client = Client::new(&daemon);
            let mut ask = json!({ "type": "fetch_agents_request", "requestId": "r",
                "scope": "active", "subscribe": {}, "includeBackground": all });
            if sync {
                ask["sync"] = json!({});
            }
            client.ask(&daemon, ask.clone()).await;
            agent_in(&daemon, cwd.clone(), workspace.workspace.clone(), &id).await;
            let told = client.hear(&daemon).await;
            let told = told.iter().any(|message| message["type"] == "agent_update");
            assert_eq!(told, all, "sync {sync}");
            let listed = client.ask(&daemon, ask).await;
            assert_eq!(!listed["entries"].as_array().unwrap().is_empty(), all);
        }
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn a_background_agent_shows_only_to_clients_that_know_it_and_ask() {
        let folder = TestFolder::new();
        let daemon = daemon(&folder).await;
        let entry = daemon.workspaces.open(&folder.0.to_string_lossy()).await;
        let workspace = entry.unwrap().workspace;
        let asks = [
            (true, true, true),
            (true, true, false),
            (true, false, true),
            (false, true, true),
            (false, true, false),
            (false, false, true),
        ];
        for (sync, known, asked) in asks {
            let all = known && asked;
            let mut client = Client::new(&daemon);
            client.outbox.form.background = known;
            let mut ask = json!({ "type": "fetch_agents_request", "requestId": "r",
                "scope": "active", "subscribe": {}, "includeBackground": asked });
            if sync {
                ask["sync"] = json!({});
            }
            client.ask(&daemon, ask.clone()).await;
            let id = format!("agent-{sync}-{known}-{asked}");
            let plan = Plan {
                id: id.clone(),
                provider: "mock".into(),
                cwd: workspace.cwd.clone(),
                workspace_id: Some(workspace.workspace_id.clone()),
                visibility: Visibility::Background,
                ..Plan::default()
            };
            daemon.agents.create(plan).await.unwrap();
            daemon.agents.announce(&id).await.unwrap();
            let told = client.hear(&daemon).await;
            let told = told.iter().any(|message| message["type"] == "agent_update");
            assert_eq!(told, all, "{id}");
            let listed = client.ask(&daemon, ask).await;
            let listed = listed["entries"].as_array().unwrap();
            assert_eq!(!listed.is_empty(), all, "{id}");
            assert!(listed.iter().all(|one| one["agent"]["background"] == true));
        }
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn a_refused_list_is_not_followed() {
        let folder = TestFolder::new();
        let daemon = daemon(&folder).await;
        let client = Client::new(&daemon);
        let ask = json!({ "type": "fetch_agents_request", "requestId": "r",
            "subscribe": {}, "sync": {} });
        let Request::FetchAgentsRequest(ask) = serde_json::from_value(ask).unwrap() else {
            panic!("another request")
        };
        let refused = answer(&daemon, List::Agents(ask), &client.outbox).await;
        assert!(matches!(refused, Err(ListError::Invalid(_))));
        agent(&daemon, &folder, "a").await;
        let agent = daemon.agents.get("a").await.unwrap();
        let update = crate::updates::Update::Agent(Box::new(agent));
        assert!(client.outbox.messages(&update, &daemon).await.is_empty());
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn a_client_sees_messages_wait_and_leave() {
        let folder = TestFolder::new();
        let daemon = daemon(&folder).await;
        agent(&daemon, &folder, "a").await;
        daemon
            .agents
            .send("a", HOLD, None, When::Now)
            .await
            .unwrap();
        let mut client = Client::new(&daemon);
        let ask = json!({ "type": "agent.queue.sync.request", "requestId": "r",
            "args": { "agentId": "a" }, "subscribe": {} });
        let empty = client.ask(&daemon, ask).await;
        assert_eq!(empty["snapshot"]["items"], json!([]));

        daemon
            .agents
            .send("a", HOLD, Some("m"), When::Next)
            .await
            .unwrap();
        let heard = client.hear(&daemon).await;
        let news = &heard.last().unwrap()["payload"];
        assert_eq!(news["prevSeq"], empty["sync"]["headSeq"]);
        assert_eq!(news["event"]["upserts"][0]["value"]["id"], "m");

        daemon.agents.cancel("a").await.unwrap();
        let heard = client.hear(&daemon).await;
        let events = heard.iter().map(|message| &message["payload"]["event"]);
        let held = events.clone().any(|event| event["meta"]["held"] == true);
        assert!(held, "{heard:?}");
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn a_client_learns_which_conversations_went_on_without_it() {
        let folder = TestFolder::new();
        let daemon = daemon(&folder).await;
        agent(&daemon, &folder, "a").await;
        agent(&daemon, &folder, "b").await;
        daemon
            .agents
            .send("b", HOLD, None, When::Now)
            .await
            .unwrap();
        let mut cursors = json!({});
        for id in ["a", "b"] {
            let epoch = daemon.agents.look(id, |_, history| history.epoch.clone());
            cursors[id] = json!({ "epoch": epoch.await.unwrap(), "seq": 0 });
        }
        let ask = json!({ "type": "agent.timeline.set_subscription.request", "requestId": "r",
            "agentIds": ["b", "a"], "cursors": cursors });
        let answer = Client::new(&daemon).ask(&daemon, ask.clone()).await;
        assert_eq!(
            answer["timelines"],
            json!({ "a": "current", "b": "behind" })
        );
        assert!(answer["agents"].get("a").is_some() && answer["agents"].get("b").is_none());

        daemon.agents.close().await;
        let answer = Client::new(&daemon).ask(&daemon, ask).await;
        assert_eq!(answer["timelines"]["a"], "behind");
        assert_eq!(answer["agents"], json!({}));
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn an_old_client_hears_when_an_agent_in_its_list_needs_the_user() {
        let folder = TestFolder::new();
        let daemon = daemon(&folder).await;
        agent(&daemon, &folder, "a").await;
        let notice = Notice {
            agent: "a".into(),
            workspace: "w".into(),
            reason: Reason::Finished,
            text: "done".into(),
            at: "t".into(),
            notifies: Default::default(),
        };
        let update = crate::updates::Update::Notice(Box::new(notice));
        for asks_for_conversations in [true, false] {
            let mut client = Client::new(&daemon);
            client.outbox.form.old = Some(Old {
                asks_for_conversations,
                asks_for_events: true,
                ..Old::default()
            });
            assert!(client.outbox.messages(&update, &daemon).await.is_empty());

            let list = json!({ "type": "fetch_agents_request", "requestId": "r", "subscribe": {} });
            client.ask(&daemon, list).await;
            let heard = client.outbox.messages(&update, &daemon).await;
            let heard = serde_json::to_value(&heard).unwrap()[0]["message"].clone();
            let payload = &heard["payload"];
            assert_eq!(payload["agentId"], "a");
            let notice = match asks_for_conversations {
                true => {
                    assert_eq!(heard["type"], "agent_attention_required");
                    payload
                }
                false => {
                    assert_eq!(heard["type"], "agent_stream");
                    assert_eq!(payload["event"]["type"], "attention_required");
                    &payload["event"]
                }
            };
            assert_eq!(notice["reason"], "finished");
            assert_eq!(notice["notification"]["body"], "done");
        }
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn a_project_goes_with_its_workspaces_after_a_warning() {
        let folder = TestFolder::new();
        let daemon = daemon(&folder).await;
        agent(&daemon, &folder, "a").await;
        let entry = daemon.agents.get("a").await.unwrap();
        let workspace = entry.workspace_id.unwrap();
        let project = daemon.workspaces.projects().await.remove(0).project_id;
        daemon
            .agents
            .send("a", HOLD, None, When::Now)
            .await
            .unwrap();
        let mut client = Client::new(&daemon);
        client.outbox.form.warnings = true;
        let list = json!({ "type": "fetch_workspaces_request", "requestId": "r",
            "subscribe": {}, "sync": {} });
        client.ask(&daemon, list.clone()).await;
        let events = vec![paseo_protocol::SessionEventSubscription::ProjectUpdate];
        client.outbox.follow_events("events".into(), events, false);

        let ask = |force: bool| {
            serde_json::from_value(json!({ "type": "project.remove.request", "requestId": "r",
                "projectId": project, "force": force }))
            .unwrap()
        };
        let blocked = remove_project(&daemon, ask(false), &client.outbox).await;
        let blocked = serde_json::to_value(blocked).unwrap()["payload"].clone();
        let warning = "1 agent is still running and will be stopped.";
        assert_eq!(
            (&blocked["accepted"], &blocked["error"]),
            (&json!(false), &json!(warning))
        );
        assert_eq!(blocked["blocked"][0]["warnings"][0]["params"]["count"], 1);
        assert_eq!(daemon.workspaces.projects().await.len(), 1);

        let removed = remove_project(&daemon, ask(true), &client.outbox).await;
        let removed = serde_json::to_value(removed).unwrap()["payload"].clone();
        assert_eq!(removed["accepted"], true, "{removed}");
        assert_eq!(removed["removedWorkspaceIds"], json!([workspace]));
        assert!(daemon.workspaces.projects().await.is_empty());
        let archived = daemon.agents.get("a").await.unwrap();
        assert!(archived.archived_at.is_some() && !archived.works());

        let heard = client.hear(&daemon).await;
        let last = |kind: &str| {
            let mut messages = heard.iter().rev();
            let message = messages.find(|message| message["type"] == kind);
            message.unwrap()["payload"].clone()
        };
        assert_eq!(last("workspace_update")["removedProjectId"], project);
        assert_eq!(last("workspace_update")["id"], workspace);
        assert_eq!(last("project.update")["kind"], "remove");
        assert_eq!(client.ask(&daemon, list).await["entries"], json!([]));
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn a_client_hears_once_that_an_agent_it_has_is_gone() {
        let folder = TestFolder::new();
        let daemon = daemon(&folder).await;
        for id in ["a", "b"] {
            agent(&daemon, &folder, id).await;
        }
        let mut client = Client::new(&daemon);
        let list = |mut extra: Value| {
            extra["type"] = "fetch_agents_request".into();
            extra["requestId"] = "1".into();
            extra["subscribe"] = json!({});
            extra
        };
        let id = |found: &Value| found["subscriptionId"].as_str().unwrap().to_owned();
        let plain = id(&client.ask(&daemon, list(json!({}))).await);
        let archived_too = json!({ "filter": { "includeArchived": true } });
        let all = id(&client.ask(&daemon, list(archived_too)).await);
        let page = json!({ "page": { "limit": 1 } });
        let part = id(&client.ask(&daemon, list(page)).await);
        let in_order = json!({ "scope": "active", "sync": {} });
        let found = client.ask(&daemon, list(in_order)).await;
        let numbered = id(&found);
        let head = found["sync"]["headSeq"].as_i64().unwrap();
        let named = json!({ "filter": { "labels": { "area": "docs" } } });
        assert_eq!(client.ask(&daemon, list(named)).await["entries"], json!([]));

        daemon.agents.archive("a").await.unwrap();
        daemon.agents.announce("a").await.unwrap();
        daemon.agents.delete("b").await.unwrap();
        let mut gone: HashMap<String, Vec<String>> = HashMap::new();
        let mut last = head;
        for message in client.hear(&daemon).await {
            let news = &message["payload"];
            if news["kind"] != "remove" {
                continue;
            }
            let subscription = news["subscriptionId"].as_str().unwrap().to_owned();
            let agent = news["agentId"].as_str().unwrap().to_owned();
            if subscription == numbered {
                last += 1;
                assert_eq!(news["seq"], last);
            }
            gone.entry(subscription).or_default().push(agent);
        }
        let part = gone.remove(&part).unwrap();
        assert!(part.contains(&"a".into()) && part.contains(&"b".into()));
        let want = [
            (all, vec!["b"]),
            (numbered, vec!["a", "b"]),
            (plain, vec!["a", "b"]),
        ];
        let want = want.map(|(name, ids)| {
            let ids = ids.into_iter().map(str::to_owned).collect();
            (name, ids)
        });
        assert_eq!(gone, HashMap::from(want));

        let archived = json!({ "filter": { "archivedOnly": true } });
        let found = client.ask(&daemon, list(archived)).await;
        assert_eq!(found["entries"][0]["agent"]["id"], "a");
        assert_eq!(found["entries"].as_array().unwrap().len(), 1);
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn the_history_has_archived_agents_and_can_be_searched_page_by_page() {
        let folder = TestFolder::new();
        let daemon = daemon(&folder).await;
        for (id, title) in [
            ("a", "Fix the parser"),
            ("b", "Parser speed"),
            ("c", "Docs"),
        ] {
            agent(&daemon, &folder, id).await;
            let nothing = serde_json::Map::new();
            let named = daemon.agents.describe(id, Some(title), &nothing);
            named.await.unwrap();
        }
        daemon.agents.archive("a").await.unwrap();
        let ask = async |mut request: Value| {
            request["type"] = "fetch_agent_history_request".into();
            request["requestId"] = "1".into();
            request["sort"] = json!([{ "key": "title", "direction": "asc" }]);
            let request = serde_json::from_value(request).unwrap();
            let answer = agent_requests::history(&daemon, request, Form::default())
                .await
                .unwrap();
            let answer = serde_json::to_value(answer).unwrap()["payload"].take();
            let entries = answer["entries"].as_array().unwrap().iter();
            let ids: Vec<_> = entries.map(|one| one["agent"]["id"].to_string()).collect();
            (ids.join(" "), answer["pageInfo"].clone())
        };
        let (all, page) = ask(json!({})).await;
        assert_eq!(all, r#""c" "a" "b""#);
        assert_eq!(page.get("totalCount"), None);
        let current = json!({ "filter": { "includeArchived": false } });
        assert_eq!(ask(current).await.0, r#""c" "b""#);

        let (first, page) = ask(json!({ "search": "prase", "page": { "limit": 1 } })).await;
        assert_eq!((&*first, &page["hasMore"]), (r#""a""#, &json!(true)));
        let next = json!({ "limit": 1, "cursor": page["nextCursor"] });
        let (second, last) = ask(json!({ "search": "prase", "page": next })).await;
        assert_eq!((&*second, &last["hasMore"]), (r#""b""#, &json!(false)));
        assert_eq!(last["prevCursor"], page["nextCursor"]);

        // The name of the folder finds everything, unless only that folder is searched.
        let place = daemon.agents.get("a").await.unwrap().workspace_id;
        let name = folder.0.file_name().unwrap().to_string_lossy().into_owned();
        assert_eq!(ask(json!({ "search": name })).await.0, all);
        let within = json!({ "search": name, "filter": { "workspaceId": place } });
        assert_eq!(ask(within).await.0, "");
    }

    #[tokio::test]
    async fn clients_hear_when_the_list_of_providers_changes() {
        let folder = TestFolder::new();
        let daemon = daemon(&folder).await;
        let mut client = Client::new(&daemon);
        let ask = |cwd: Option<&str>| {
            let mut ask = json!({ "requestId": "r" });
            ask["type"] = "get_providers_snapshot_request".into();
            if let Some(cwd) = cwd {
                ask["cwd"] = cwd.into();
            }
            serde_json::from_value(ask).unwrap()
        };
        let form = client.outbox.form;
        let folders = [None, Some("/")];
        for folder in folders {
            provider_requests::list(&daemon, ask(folder), form);
            let folder = folder.map(str::to_owned);
            daemon.agents.catalogs().all(&folder).await;
        }
        while client.inbox.queue.try_recv().is_ok() {}
        // Nothing changed.
        provider_requests::list(&daemon, ask(None), form);
        assert!(client.inbox.queue.try_recv().is_err());

        let none = || Ok::<_, ()>(Known::new(Providers::new()));
        daemon.agents.replace_providers(none).await.unwrap();
        let mut folders = vec![];
        while let Ok(Outgoing::Update(update)) = client.inbox.queue.try_recv() {
            // This client did not ask to hear of it.
            client.outbox.form.old = None;
            assert!(client.outbox.messages(&update, &daemon).await.is_empty());
            // An old one hears without asking.
            client.outbox.form.old = Some(Old::default());
            let messages = client.outbox.messages(&update, &daemon).await;
            assert_eq!(messages.len(), 1);
            let message = serde_json::to_value(&messages[0]).unwrap()["message"].take();
            assert_eq!(message["type"], "providers_snapshot_update");
            assert_eq!(message["payload"]["entries"], json!([]));
            folders.push(message["payload"]["cwd"].as_str().map(str::to_owned));
        }
        folders.sort();
        assert_eq!(folders, [None, Some("/".into())]);
    }
}
