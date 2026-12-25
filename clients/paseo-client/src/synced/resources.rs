//! The lists that a daemon keeps in sync.

use std::cmp::Ordering;

use paseo_protocol::{
    AgentQueueSyncRequestMessage, AgentQueueSyncRequestMessageArgs,
    AgentQueueSyncRequestMessageType, AgentQueueSyncResponseMessage,
    AgentQueueSyncResponseMessagePayloadDelta, AgentQueueSyncResponseMessagePayloadSnapshot,
    AgentQueueSyncResponseMessagePayloadSnapshotMeta, ArchiveHeadMeta, ArchivedAgentHeadItem,
    ArchivedAgentHeadSyncRequestMessage, ArchivedAgentHeadSyncRequestMessageArgs,
    ArchivedAgentHeadSyncRequestMessageType, ArchivedAgentHeadSyncResponseMessage,
    ArchivedAgentHeadSyncResponseMessagePayloadDelta,
    ArchivedAgentHeadSyncResponseMessagePayloadSnapshot, ArchivedWorkspaceHeadItem,
    ArchivedWorkspaceHeadSyncRequestMessage, ArchivedWorkspaceHeadSyncRequestMessageArgs,
    ArchivedWorkspaceHeadSyncRequestMessageType, ArchivedWorkspaceHeadSyncResponseMessage,
    ArchivedWorkspaceHeadSyncResponseMessagePayloadDelta,
    ArchivedWorkspaceHeadSyncResponseMessagePayloadSnapshot, QueuedAgentMessagePayload,
    SessionInboundMessage, SessionOutboundMessage, SyncCursor, SyncResponseMetaMode, SyncSubscribe,
};

use super::{Answer, Changes, Content, Cursor, Numbered, Removed, Resource, Snapshot, Update};
use crate::questions::RequestId;

/// The messages that wait for one agent, in the order in which it gets them. The list says whether
/// they wait for the user to go on.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AgentQueue {
    pub agent: String,
}

/// The workspaces that were archived last: up to 100 by the user, and 100 in the background.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WorkspaceArchive;

/// The 100 agents of a workspace that were archived last, without the agents they started.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AgentArchive {
    pub workspace: String,
}

/// How a list travels. The generated messages have the same shape under different names.
macro_rules! travels {
    ($request:ident($asked:ident, $asked_type:ident) = $name:literal,
     $response:ident($answer:ident, $snapshot:ident, $delta:ident) = $answer_name:literal,
     $update:ident) => {
        type Response = $answer;
        const NAME: &'static str = $name;
        const ANSWER: &'static str = $answer_name;

        fn request(
            &self,
            id: &RequestId,
            subscribes: bool,
            after: Option<&Cursor>,
        ) -> SessionInboundMessage {
            SessionInboundMessage::$request(Box::new($asked {
                r#type: $asked_type::$request,
                request_id: id.to_string(),
                args: self.args(),
                subscribe: subscribes.then_some(SyncSubscribe {
                    subscription_id: None,
                }),
                sync: after.map(|cursor| SyncCursor {
                    epoch: cursor.epoch.clone(),
                    after_seq: cursor.seq,
                }),
                page: None,
            }))
        }

        fn response(message: &SessionOutboundMessage) -> Option<&$answer> {
            match message {
                SessionOutboundMessage::$response(answer) => Some(answer),
                _ => None,
            }
        }

        fn answer(response: &$answer) -> Result<Answer<Self>, String> {
            let payload = &response.payload;
            if let Some(error) = payload.error.as_ref().filter(|error| !error.is_empty()) {
                return Err(error.clone());
            }
            let snapshot = |sent: &$snapshot| Snapshot {
                items: numbered!(sent.items),
                about: sent.meta.clone(),
            };
            Ok(Answer {
                content: payload.sync.as_ref().and_then(|sync| match sync.mode {
                    SyncResponseMetaMode::Snapshot => payload
                        .snapshot
                        .as_ref()
                        .map(|sent| Content::All(snapshot(sent))),
                    SyncResponseMetaMode::Changes => payload
                        .delta
                        .as_ref()
                        .map(|sent| Content::Changes(changes!($delta, sent))),
                }),
                cursor: payload.sync.as_ref().map(|sync| Cursor {
                    epoch: sync.epoch.clone(),
                    seq: sync.head_seq,
                }),
                has_newer: payload.sync.as_ref().and_then(|sync| sync.has_newer) == Some(true),
            })
        }

        fn update(message: &SessionOutboundMessage) -> Option<Update<Self>> {
            let SessionOutboundMessage::$update(update) = message else {
                return None;
            };
            let payload = &update.payload;
            Some(Update {
                cursor: Cursor {
                    epoch: payload.epoch.clone(),
                    seq: payload.seq,
                },
                after: payload.prev_seq,
                changes: changes!($delta, &payload.event),
            })
        }
    };
}

macro_rules! numbered {
    ($items:expr) => {
        $items
            .iter()
            .map(|item| Numbered {
                seq: item.seq,
                value: item.value.clone(),
            })
            .collect()
    };
}

macro_rules! changes {
    ($delta:ident, $sent:expr) => {{
        let sent: &$delta = $sent;
        Changes {
            upserts: numbered!(sent.upserts),
            removals: sent
                .removals
                .iter()
                .map(|removed| Removed {
                    id: removed.id.clone(),
                    seq: removed.seq,
                })
                .collect(),
            about: sent.meta.clone(),
        }
    }};
}

impl Resource for AgentQueue {
    type Item = QueuedAgentMessagePayload;
    type About = AgentQueueSyncResponseMessagePayloadSnapshotMeta;

    fn key(&self) -> &str {
        &self.agent
    }

    fn id(item: &Self::Item) -> &str {
        &item.id
    }

    fn order(left: &Self::Item, right: &Self::Item) -> Ordering {
        left.seq.cmp(&right.seq)
    }

    travels!(
        AgentQueueSyncRequest(
            AgentQueueSyncRequestMessage,
            AgentQueueSyncRequestMessageType
        ) = "agent.queue.sync.request",
        AgentQueueSyncResponse(
            AgentQueueSyncResponseMessage,
            AgentQueueSyncResponseMessagePayloadSnapshot,
            AgentQueueSyncResponseMessagePayloadDelta
        ) = "agent.queue.sync.response",
        AgentQueueUpdate
    );
}

impl AgentQueue {
    fn args(&self) -> AgentQueueSyncRequestMessageArgs {
        AgentQueueSyncRequestMessageArgs {
            agent_id: self.agent.clone(),
        }
    }
}

impl Resource for WorkspaceArchive {
    type Item = ArchivedWorkspaceHeadItem;
    type About = ArchiveHeadMeta;

    fn key(&self) -> &str {
        "head"
    }

    fn id(item: &Self::Item) -> &str {
        &item.workspace_id
    }

    fn order(left: &Self::Item, right: &Self::Item) -> Ordering {
        let newest_first = right.archived_at.cmp(&left.archived_at);
        newest_first.then_with(|| left.workspace_id.cmp(&right.workspace_id))
    }

    travels!(
        WorkspaceArchiveSyncRequest(
            ArchivedWorkspaceHeadSyncRequestMessage,
            ArchivedWorkspaceHeadSyncRequestMessageType
        ) = "workspace.archive.sync.request",
        WorkspaceArchiveSyncResponse(
            ArchivedWorkspaceHeadSyncResponseMessage,
            ArchivedWorkspaceHeadSyncResponseMessagePayloadSnapshot,
            ArchivedWorkspaceHeadSyncResponseMessagePayloadDelta
        ) = "workspace.archive.sync.response",
        WorkspaceArchiveUpdate
    );
}

impl WorkspaceArchive {
    fn args(&self) -> ArchivedWorkspaceHeadSyncRequestMessageArgs {
        ArchivedWorkspaceHeadSyncRequestMessageArgs {}
    }
}

impl Resource for AgentArchive {
    type Item = ArchivedAgentHeadItem;
    type About = ArchiveHeadMeta;

    fn key(&self) -> &str {
        &self.workspace
    }

    fn id(item: &Self::Item) -> &str {
        &item.id
    }

    fn order(left: &Self::Item, right: &Self::Item) -> Ordering {
        let newest_first = right.archived_at.cmp(&left.archived_at);
        newest_first.then_with(|| left.id.cmp(&right.id))
    }

    travels!(
        AgentArchiveSyncRequest(
            ArchivedAgentHeadSyncRequestMessage,
            ArchivedAgentHeadSyncRequestMessageType
        ) = "agent.archive.sync.request",
        AgentArchiveSyncResponse(
            ArchivedAgentHeadSyncResponseMessage,
            ArchivedAgentHeadSyncResponseMessagePayloadSnapshot,
            ArchivedAgentHeadSyncResponseMessagePayloadDelta
        ) = "agent.archive.sync.response",
        AgentArchiveUpdate
    );
}

impl AgentArchive {
    fn args(&self) -> ArchivedAgentHeadSyncRequestMessageArgs {
        ArchivedAgentHeadSyncRequestMessageArgs {
            workspace_id: self.workspace.clone(),
        }
    }
}
