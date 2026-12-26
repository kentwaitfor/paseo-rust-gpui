//! The latest of what was put away, so that a client can show and search it at once.

use std::collections::HashMap;

use paseo_core::agents::Visibility;
use paseo_core::copies::{Tracked, Update as Changes, Whole};
use paseo_protocol::{
    ArchiveHeadMeta, ArchivedAgentHeadItem, ArchivedAgentHeadSyncRequestMessage,
    ArchivedAgentHeadSyncResponseMessage, ArchivedAgentHeadSyncResponseMessagePayload,
    ArchivedAgentHeadSyncResponseMessagePayloadDelta,
    ArchivedAgentHeadSyncResponseMessagePayloadSnapshot,
    ArchivedAgentHeadSyncResponseMessagePayloadSnapshotItemsItem, ArchivedAgentHeadUpdateMessage,
    ArchivedAgentHeadUpdateMessagePayload, ArchivedWorkspaceHeadItem,
    ArchivedWorkspaceHeadSyncRequestMessage, ArchivedWorkspaceHeadSyncResponseMessage,
    ArchivedWorkspaceHeadSyncResponseMessagePayload,
    ArchivedWorkspaceHeadSyncResponseMessagePayloadDelta,
    ArchivedWorkspaceHeadSyncResponseMessagePayloadSnapshot,
    ArchivedWorkspaceHeadSyncResponseMessagePayloadSnapshotItemsItem,
    ArchivedWorkspaceHeadUpdateMessage, ArchivedWorkspaceHeadUpdateMessagePayload,
    SessionOutboundMessage, SyncCursor, VersionedRemoval,
};
use tokio::sync::Mutex;
use uuid::Uuid;

use super::{Lists, number};
use crate::connections::outbox::Outbox;
use crate::connections::{Daemon, archives, subscription_id};
use crate::updates::Update;

/// How many workspaces, how many in the background, and how many agents of a workspace there are.
const LIMIT: usize = 100;
/// How many agents come with a workspace, so that a client can search their titles.
const AGENTS: usize = 50;

/// What a list has the latest of.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Of {
    /// Clients that do not know workspaces without a project have a list of their own.
    Workspaces { projectless: bool },
    /// The agents of this workspace.
    Agents(String),
}

/// An entry in a list. What is said about the whole list has a number too.
#[derive(Debug, Clone, PartialEq)]
enum Entry<T> {
    Item(T),
    Meta(ArchiveHeadMeta),
}

type Head<T> = Tracked<Entry<T>>;

pub struct Heads {
    /// The name of the count in the list without workspaces that have no project.
    count: String,
    workspaces: Mutex<Head<ArchivedWorkspaceHeadItem>>,
    with_project: Mutex<Head<ArchivedWorkspaceHeadItem>>,
    /// Only those that somebody asked for, by workspace.
    agents: Mutex<HashMap<String, Head<ArchivedAgentHeadItem>>>,
}

impl Default for Heads {
    fn default() -> Self {
        Self {
            count: Uuid::new_v4().to_string(),
            workspaces: Mutex::default(),
            with_project: Mutex::default(),
            agents: Mutex::default(),
        }
    }
}

const META: &str = "meta";
const ITEM: &str = "item:";

fn set<T: Clone + PartialEq>(
    head: &mut Head<T>,
    items: Vec<T>,
    meta: ArchiveHeadMeta,
    id: impl Fn(&T) -> &str,
) {
    let items = items.into_iter();
    let items = items.map(|item| (format!("{ITEM}{}", id(&item)), Entry::Item(item)));
    head.set_all(items.chain([(META.to_owned(), Entry::Meta(meta))]));
}

impl Lists {
    fn epoch(&self, of: &Of) -> String {
        match of {
            Of::Workspaces { projectless: false } => self.heads.count.clone(),
            _ => self.count.clone(),
        }
    }

    async fn workspace_head(
        &self,
        daemon: &Daemon,
        projectless: bool,
        after: Result<u64, Whole>,
    ) -> Changes<Entry<ArchivedWorkspaceHeadItem>> {
        let head = match projectless {
            true => &self.heads.workspaces,
            false => &self.heads.with_project,
        };
        let mut head = head.lock().await;
        let away = archives::in_order(daemon, projectless).await;
        let mut agents = archives::by_workspace(daemon.agents.all(true).await);
        let (hidden, usual): (Vec<_>, Vec<_>) =
            away.into_iter().partition(|(one, _)| one.background);
        let has_older = usual.len() > LIMIT || hidden.len() > LIMIT;
        let mut cut = false;
        let latest = usual.into_iter().take(LIMIT);
        let latest = latest.chain(hidden.into_iter().take(LIMIT));
        let items = latest.map(|(workspace, project)| {
            let mut agents = agents.remove(&workspace.workspace_id).unwrap_or_default();
            agents.retain(|one| archives::shows(&workspace, one));
            // The last one that was used opens with the workspace. Of the others, a client can
            // only search the titles.
            let mut first = true;
            agents.retain(|one| {
                std::mem::take(&mut first)
                    || one.title.as_ref().is_some_and(|title| !title.is_empty())
            });
            cut |= agents.len() > AGENTS;
            let agents = agents
                .iter()
                .take(AGENTS)
                .map(|agent| archives::describe(agent));
            let background = workspace.background;
            let row = archives::row(workspace, project, agents.collect());
            ArchivedWorkspaceHeadItem {
                workspace_id: row.workspace_id,
                project_id: row.project_id,
                project_name: row.project_name,
                name: row.name,
                branch: row.branch,
                archived_at: row.archived_at,
                agents: row.agents,
                background,
            }
        });
        let items = items.collect();
        let complete = !has_older && !cut;
        let meta = ArchiveHeadMeta {
            has_older,
            complete,
        };
        set(&mut head, items, meta, |item| &item.workspace_id);
        head.read(after)
    }

    async fn agent_head(
        &self,
        daemon: &Daemon,
        workspace: &str,
        after: Result<u64, Whole>,
    ) -> Changes<Entry<ArchivedAgentHeadItem>> {
        let mut heads = self.heads.agents.lock().await;
        let entry = daemon.workspaces.find(workspace).await;
        let background = entry.is_some_and(|entry| entry.workspace.background);
        let mut agents = daemon.agents.all(true).await;
        // Helpers are archived with the agent that they work for, and belong to it.
        agents.retain(|agent| {
            agent.archived_at.is_some()
                && agent.workspace_id.as_deref() == Some(workspace)
                && agent.parent().is_none()
                && (background || agent.visibility != Visibility::Background)
        });
        let mut items: Vec<_> = agents
            .into_iter()
            .map(|agent| ArchivedAgentHeadItem {
                id: agent.id.clone(),
                title: agent.title.clone(),
                provider: agent.provider.clone(),
                archived_at: agent.archived_at.clone().unwrap_or_default(),
            })
            .collect();
        items.sort_by(|one, other| {
            archives::latest_first((&one.archived_at, &one.id), (&other.archived_at, &other.id))
        });
        let has_older = items.len() > LIMIT;
        items.truncate(LIMIT);
        let head = heads.entry(workspace.to_owned()).or_default();
        let meta = ArchiveHeadMeta {
            has_older,
            complete: !has_older,
        };
        set(head, items, meta, |item| &item.id);
        head.read(after)
    }

    /// Whether an update can change a list. Most updates are about agents at work, which cannot.
    pub async fn changes(&self, daemon: &Daemon, of: &Of, update: &Update) -> bool {
        match (of, update) {
            (
                Of::Workspaces { .. },
                Update::Workspace(_) | Update::Project(_) | Update::ProjectRemoved { .. },
            ) => true,
            (Of::Workspaces { .. }, Update::Agent(agent) | Update::AsSaved(agent)) => {
                let Some(id) = &agent.workspace_id else {
                    return false;
                };
                let entry = daemon.workspaces.find(id).await;
                entry.is_some_and(|entry| entry.workspace.archived_at.is_some())
            }
            (Of::Workspaces { .. }, Update::Removed { workspace, .. }) => workspace.is_some(),
            (Of::Agents(workspace), Update::Workspace(id)) => id == workspace,
            (Of::Agents(workspace), Update::Removed { workspace: of, .. }) => {
                of.as_ref() == Some(workspace)
            }
            (Of::Agents(workspace), Update::Agent(agent) | Update::AsSaved(agent)) => {
                let here = agent.workspace_id.as_ref() == Some(workspace);
                if here && agent.archived_at.is_some() {
                    return true;
                }
                // It may have come back or moved away.
                let heads = self.heads.agents.lock().await;
                let head = heads.get(workspace);
                head.is_some_and(|head| head.has(&format!("{ITEM}{}", agent.id)))
            }
            _ => false,
        }
    }

    /// What a client that follows a list did not hear yet, and the number of the last change.
    pub async fn head_news(
        &self,
        daemon: &Daemon,
        of: &Of,
        told: u64,
        subscription: &str,
    ) -> Option<(u64, SessionOutboundMessage)> {
        let subscription_id = Some(subscription.to_owned());
        let (epoch, prev_seq) = (self.epoch(of), number(told));
        match of {
            Of::Workspaces { projectless } => {
                let changes = self.workspace_head(daemon, *projectless, Ok(told)).await;
                let last = changes.last;
                let payload = ArchivedWorkspaceHeadUpdateMessagePayload {
                    subscription_id,
                    epoch,
                    prev_seq,
                    seq: number(last),
                    event: workspace_delta(changes),
                };
                let message = ArchivedWorkspaceHeadUpdateMessage {
                    r#type: Default::default(),
                    payload,
                };
                let message = SessionOutboundMessage::WorkspaceArchiveUpdate(Box::new(message));
                (last > told).then_some((last, message))
            }
            Of::Agents(workspace) => {
                let changes = self.agent_head(daemon, workspace, Ok(told)).await;
                let last = changes.last;
                let payload = ArchivedAgentHeadUpdateMessagePayload {
                    subscription_id,
                    epoch,
                    prev_seq,
                    seq: number(last),
                    event: agent_delta(changes),
                };
                let message = ArchivedAgentHeadUpdateMessage {
                    r#type: Default::default(),
                    payload,
                };
                let message = SessionOutboundMessage::AgentArchiveUpdate(Box::new(message));
                (last > told).then_some((last, message))
            }
        }
    }

    fn after_cursor(&self, of: &Of, cursor: Option<&SyncCursor>) -> Result<u64, Whole> {
        match cursor {
            None => Err(Whole::New),
            Some(cursor) if cursor.epoch != self.epoch(of) => Err(Whole::OtherCount),
            Some(cursor) => u64::try_from(cursor.after_seq).map_err(|_| Whole::TooOld),
        }
    }
}

macro_rules! delta {
    ($name:ident, $item:ty, $delta:ident, $versioned:ident) => {
        fn $name(changes: Changes<Entry<$item>>) -> $delta {
            let mut meta = None;
            let mut upserts = vec![];
            for (seq, entry) in changes.entries {
                match entry {
                    Entry::Meta(about) => meta = Some(about),
                    Entry::Item(value) => upserts.push($versioned {
                        seq: number(seq),
                        value,
                    }),
                }
            }
            let removals = changes.removed.into_iter().filter_map(|(seq, id)| {
                Some(VersionedRemoval {
                    id: id.strip_prefix(ITEM)?.to_owned(),
                    seq: number(seq),
                })
            });
            $delta {
                upserts,
                removals: removals.collect(),
                meta,
            }
        }
    };
}

delta!(
    workspace_delta,
    ArchivedWorkspaceHeadItem,
    ArchivedWorkspaceHeadSyncResponseMessagePayloadDelta,
    ArchivedWorkspaceHeadSyncResponseMessagePayloadSnapshotItemsItem
);
delta!(
    agent_delta,
    ArchivedAgentHeadItem,
    ArchivedAgentHeadSyncResponseMessagePayloadDelta,
    ArchivedAgentHeadSyncResponseMessagePayloadSnapshotItemsItem
);

/// Fills in the answer to a client that wants a list, and follows the list if it asks for that.
macro_rules! respond {
    ($daemon:ident, $request:ident, $outbox:ident, $of:expr, $changes:expr,
     $payload:ident, $snapshot:ident, $delta:ident) => {{
        let lists = &$daemon.lists;
        let of: Of = $of;
        let wanted = $request.subscribe.as_ref();
        let named = wanted.and_then(|wanted| wanted.subscription_id.as_deref());
        let mut payload = $payload {
            request_id: $request.request_id.clone(),
            subscription_id: None,
            sync: None,
            snapshot: None,
            delta: None,
            error: None,
        };
        let refused = match &of {
            Of::Agents(workspace) if $daemon.workspaces.find(workspace).await.is_none() => {
                Some("Workspace not found".to_owned())
            }
            _ => {
                let allowed = subscription_id::allow($outbox.form, named);
                allowed.err().map(|refusal| refusal.to_string())
            }
        };
        if refused.is_some() {
            payload.error = refused;
        } else {
            let after = lists.after_cursor(&of, $request.sync.as_ref());
            let changes = $changes(after).await;
            payload.sync = Some(lists.sync(lists.epoch(&of), &changes));
            if wanted.is_some() {
                let id = subscription_id::new(named);
                $outbox.follow_head(id.clone(), of, changes.last);
                payload.subscription_id = Some(id);
            }
            let whole = changes.whole.is_some();
            let delta = $delta(changes);
            match delta.meta {
                Some(meta) if whole => {
                    payload.snapshot = Some($snapshot {
                        items: delta.upserts,
                        meta,
                    });
                }
                _ => payload.delta = Some(delta),
            }
        }
        payload
    }};
}

pub async fn workspaces(
    daemon: &Daemon,
    request: ArchivedWorkspaceHeadSyncRequestMessage,
    outbox: &Outbox,
) -> SessionOutboundMessage {
    let projectless = outbox.form.projectless;
    let payload = respond!(
        daemon,
        request,
        outbox,
        Of::Workspaces { projectless },
        |after| daemon.lists.workspace_head(daemon, projectless, after),
        ArchivedWorkspaceHeadSyncResponseMessagePayload,
        ArchivedWorkspaceHeadSyncResponseMessagePayloadSnapshot,
        workspace_delta
    );
    let message = ArchivedWorkspaceHeadSyncResponseMessage {
        r#type: Default::default(),
        payload,
    };
    SessionOutboundMessage::WorkspaceArchiveSyncResponse(Box::new(message))
}

pub async fn agents(
    daemon: &Daemon,
    request: ArchivedAgentHeadSyncRequestMessage,
    outbox: &Outbox,
) -> SessionOutboundMessage {
    let workspace = &request.args.workspace_id;
    let payload = respond!(
        daemon,
        request,
        outbox,
        Of::Agents(workspace.clone()),
        |after| daemon.lists.agent_head(daemon, workspace, after),
        ArchivedAgentHeadSyncResponseMessagePayload,
        ArchivedAgentHeadSyncResponseMessagePayloadSnapshot,
        agent_delta
    );
    let message = ArchivedAgentHeadSyncResponseMessage {
        r#type: Default::default(),
        payload,
    };
    SessionOutboundMessage::AgentArchiveSyncResponse(Box::new(message))
}
