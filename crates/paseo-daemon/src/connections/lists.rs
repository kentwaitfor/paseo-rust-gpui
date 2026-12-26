//! Lists that clients keep a copy of, and conversations that they follow.
//!
//! These are answered by the connection itself, between two updates. So the answer has everything
//! that was told before it, and what comes after it is news to the client.

use std::collections::HashMap;

use paseo_core::agents::Reach;
use paseo_core::copies::{Tracked, Update, Whole};
use paseo_protocol::{
    AgentQueueSyncRequestMessage, ArchivedAgentHeadSyncRequestMessage,
    ArchivedWorkspaceHeadSyncRequestMessage, CreationSnapshotWorkspace, CreationSubscribeRequest,
    DaemonClientsListRequest, FetchAgentsRequestMessage, FetchAgentsRequestMessageSync,
    FetchAgentsResponseMessagePayloadEntriesItem, FetchWorkspacesRequestMessage,
    ProjectListRequestMessage, ProjectListResponseMessagePayloadSync,
    ProjectListResponseMessagePayloadSyncMode, ProjectListResponseMessagePayloadSyncReason,
    ProjectListResponseMessagePayloadSyncRemovalsItem,
    ProviderInstallationUpdateSubscribeRequestMessage, SessionOutboundMessage,
    SetAgentTimelineSubscriptionRequestMessage, SubscribeTerminalsRequest,
    SubscriptionReleaseRequest, SubscriptionReleaseResponse, SubscriptionReleaseResponsePayload,
    SyncResponseMeta, SyncResponseMetaMode, SyncResponseMetaReason, UnsubscribeTerminalsRequest,
    WorkspaceLabelListRequest, WorkspaceProjectDescriptorPayload, WorkspaceSetupSubscribeRequest,
};
use tokio::sync::Mutex;
use uuid::Uuid;

use super::agent_requests::ListError;
use super::outbox::{Outbox, TerminalFilter};
use super::{Daemon, program_requests, setup_requests};

mod agents;
mod clients;
mod creation;
mod heads;
mod labels;
mod projects;
mod queue;
mod terminals;
mod timelines;
mod workspaces;

pub use heads::Of as HeadOf;
pub use projects::project;
pub use terminals::{once as terminals_once, terminals_changed};

/// A request that the connection answers itself.
pub enum List {
    Agents(Box<FetchAgentsRequestMessage>),
    Workspaces(Box<FetchWorkspacesRequestMessage>),
    Projects(Box<ProjectListRequestMessage>),
    Queue(Box<AgentQueueSyncRequestMessage>),
    ArchivedWorkspaces(Box<ArchivedWorkspaceHeadSyncRequestMessage>),
    ArchivedAgents(Box<ArchivedAgentHeadSyncRequestMessage>),
    Timelines(Box<SetAgentTimelineSubscriptionRequestMessage>),
    Creation(Box<CreationSubscribeRequest>),
    Setup(Box<WorkspaceSetupSubscribeRequest>),
    Program(Box<ProviderInstallationUpdateSubscribeRequestMessage>),
    Labels(Box<WorkspaceLabelListRequest>),
    Clients(Box<DaemonClientsListRequest>),
    Terminals(Box<SubscribeTerminalsRequest>),
    /// Waits its turn too, so that it never comes before the subscription it ends.
    LeaveTerminals(Box<UnsubscribeTerminalsRequest>),
    /// The same goes for this.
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
    queues: Mutex<HashMap<String, Tracked<queue::Waiting>>>,
    heads: heads::Heads,
}

impl Default for Lists {
    fn default() -> Self {
        Self {
            count: Uuid::new_v4().to_string(),
            agents: Mutex::default(),
            workspaces: Mutex::default(),
            projects: Mutex::default(),
            queues: Mutex::default(),
            heads: heads::Heads::default(),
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

    /// The same for the lists that are asked for with a cursor.
    fn sync<T>(&self, epoch: String, update: &Update<T>) -> SyncResponseMeta {
        SyncResponseMeta {
            mode: match update.whole {
                Some(_) => SyncResponseMetaMode::Snapshot,
                None => SyncResponseMetaMode::Changes,
            },
            epoch,
            head_seq: number(update.last),
            start_seq: None,
            has_older: None,
            has_newer: None,
            reason: update.whole.map(|why| match why {
                Whole::New => SyncResponseMetaReason::NoCursor,
                Whole::OtherCount => SyncResponseMetaReason::EpochChanged,
                Whole::TooOld => SyncResponseMetaReason::CursorExpired,
            }),
        }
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
            Self::Labels(request) => request.subscribe.as_ref()?.subscription_id.as_deref(),
            Self::Workspaces(request) => request.subscribe.as_ref()?.subscription_id.as_deref(),
            _ => None,
        }
    }
}

/// Answers, and starts what the client wants to follow. `None` if there is no answer.
pub async fn answer(
    daemon: &Daemon,
    list: List,
    outbox: &Outbox,
) -> Result<Option<SessionOutboundMessage>, ListError> {
    Ok(Some(match list {
        List::Agents(request) => agents::answer(daemon, *request, outbox).await?,
        List::Workspaces(request) => workspaces::answer(daemon, *request, outbox).await?,
        List::Projects(request) => projects::answer(daemon, *request, outbox).await,
        List::Queue(request) => queue::answer(daemon, *request, outbox).await,
        List::ArchivedWorkspaces(request) => heads::workspaces(daemon, *request, outbox).await,
        List::ArchivedAgents(request) => heads::agents(daemon, *request, outbox).await,
        List::Timelines(request) => timelines::answer(daemon, *request, outbox).await,
        List::Creation(request) => creation::answer(daemon, *request, outbox).await,
        List::Setup(request) => setup_requests::subscribe(daemon, *request, outbox).await?,
        List::Program(request) => program_requests::subscribe(daemon, *request, outbox)?,
        List::Labels(request) => labels::answer(daemon, *request, outbox).await,
        List::Clients(request) => clients::answer(daemon, *request, outbox),
        List::Terminals(request) => terminals::answer(daemon, *request, outbox).await?,
        List::LeaveTerminals(request) => {
            outbox.leave_terminals(&TerminalFilter {
                cwd: request.cwd,
                workspace: request.workspace_id,
            });
            return Ok(None);
        }
        List::Release(request) => {
            outbox.release(&request.subscription_id);
            SessionOutboundMessage::SubscriptionReleaseResponse(Box::new(
                SubscriptionReleaseResponse {
                    r#type: Default::default(),
                    payload: SubscriptionReleaseResponsePayload {
                        request_id: request.request_id,
                        subscription_id: request.subscription_id,
                    },
                },
            ))
        }
    }))
}

#[cfg(test)]
pub(super) mod tests;
