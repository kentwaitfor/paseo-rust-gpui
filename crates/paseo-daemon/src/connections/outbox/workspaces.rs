//! News about projects and workspaces, for clients that follow them.

use std::collections::{HashMap, HashSet};

use paseo_core::agents::Reach;
use paseo_protocol::{
    CreationSnapshotWorkspace, DaemonFrame, ProjectUpdateMessage, ProjectUpdateMessagePayload,
    ProjectUpdateMessagePayloadRemove, ProjectUpdateMessagePayloadUpsert,
    SessionEventSubscription as Event, SessionOutboundMessage, WorkspaceProjectDescriptorPayload,
    WorkspaceUpdateMessage, WorkspaceUpdateMessagePayload, WorkspaceUpdateMessagePayloadRemove,
    WorkspaceUpdateMessagePayloadUpsert,
};

use super::Outbox;
use crate::connections::server_info::session;
use crate::connections::{Daemon, lists};
use crate::workspaces::Filter;

pub struct WantedWorkspaces {
    pub(super) subscription: String,
    filter: Filter,
    count: Option<String>,
    /// The workspaces that the client has, so that it only hears of the end of those.
    held: HashSet<String>,
    /// What the client heard last, so that it hears only about changes.
    told: HashMap<String, CreationSnapshotWorkspace>,
}

/// A workspace is not in the list any more.
#[derive(Clone, Default)]
pub struct Gone {
    /// The last one of this project went with it.
    empty: Option<WorkspaceProjectDescriptorPayload>,
    /// This project is gone too.
    project: Option<String>,
}

impl WantedWorkspaces {
    pub(super) fn remove(&mut self, id: &str, gone: Gone, seq: i64) -> DaemonFrame {
        self.held.remove(id);
        self.told.remove(id);
        let remove = WorkspaceUpdateMessagePayloadRemove {
            subscription_id: Some(self.subscription.clone()),
            kind: Default::default(),
            id: id.into(),
            empty_project: gone.empty,
            removed_project_id: gone.project,
            seq: self.count.as_ref().map(|_| seq),
            generation: self.count.clone(),
        };
        workspace_update(WorkspaceUpdateMessagePayload::Remove(Box::new(remove)))
    }
}

fn workspace_update(payload: WorkspaceUpdateMessagePayload) -> DaemonFrame {
    let message = WorkspaceUpdateMessage {
        r#type: Default::default(),
        payload,
    };
    session(SessionOutboundMessage::WorkspaceUpdate(Box::new(message)))
}

impl Outbox {
    pub fn follow_workspaces(
        &self,
        subscription: String,
        filter: Filter,
        count: Option<String>,
        held: HashSet<String>,
    ) {
        let mut wanted = self.wanted();
        self.make_room(&mut wanted.workspaces);
        wanted.workspaces.push(WantedWorkspaces {
            subscription,
            filter,
            count,
            held,
            told: HashMap::new(),
        });
    }

    pub(super) async fn workspace(&self, id: &str, daemon: &Daemon) -> Vec<DaemonFrame> {
        if self.wanted().workspaces.is_empty() {
            return vec![];
        }
        let Some(entry) = daemon.workspaces.find(id).await else {
            return vec![];
        };
        let (described, seq) = daemon.lists.workspace(daemon, id).await;
        let mut messages = vec![];
        let Some(described) = described else {
            let empty = match entry.project {
                Some(project) => {
                    let filter = Filter {
                        project: Some(project.project_id),
                        ..Filter::default()
                    };
                    daemon.workspaces.empty_projects(&filter).await.pop()
                }
                None => None,
            };
            let gone = Gone {
                empty: empty.as_ref().map(lists::project),
                project: None,
            };
            for wanted in &mut self.wanted().workspaces {
                if wanted.held.contains(id) {
                    messages.push(wanted.remove(id, gone.clone(), seq));
                }
            }
            return messages;
        };
        for wanted in &mut self.wanted().workspaces {
            if !wanted.filter.fits(&entry) || wanted.told.get(id) == Some(&described) {
                continue;
            }
            wanted.told.insert(id.to_owned(), described.clone());
            wanted.held.insert(id.to_owned());
            let upsert = WorkspaceUpdateMessagePayloadUpsert {
                subscription_id: Some(wanted.subscription.clone()),
                kind: Default::default(),
                workspace: described.clone(),
                seq: wanted.count.as_ref().map(|_| seq),
                generation: wanted.count.clone(),
            };
            let payload = WorkspaceUpdateMessagePayload::Upsert(Box::new(upsert));
            messages.push(workspace_update(payload));
        }
        messages
    }

    pub(super) async fn removed_project(
        &self,
        project: &str,
        workspaces: &[String],
        daemon: &Daemon,
    ) -> Vec<DaemonFrame> {
        let mut messages = vec![];
        // Without a workspace, the project stands for one.
        let itself = [project.to_owned()];
        let ids = if workspaces.is_empty() {
            &itself
        } else {
            workspaces
        };
        for id in ids {
            let (_, seq) = daemon.lists.workspace(daemon, id).await;
            let gone = Gone {
                empty: None,
                project: Some(project.into()),
            };
            let mut wanted = self.wanted();
            let wanted = wanted.workspaces.iter_mut();
            messages.extend(wanted.map(|wanted| wanted.remove(id, gone.clone(), seq)));
        }
        messages
    }

    pub(super) async fn project(&self, id: &str, daemon: &Daemon) -> Vec<DaemonFrame> {
        let subscriptions = self.followers(Event::ProjectUpdate);
        if subscriptions.is_empty() {
            return vec![];
        }
        let (project, seq) = daemon.lists.project(daemon, id).await;
        let generation = Some(daemon.lists.count(Reach::Nothing));
        let message = |subscription_id: Option<String>| {
            let payload = match &project {
                Some(project) => ProjectUpdateMessagePayload::Upsert(Box::new(
                    ProjectUpdateMessagePayloadUpsert {
                        subscription_id: subscription_id.clone(),
                        kind: Default::default(),
                        project: project.clone(),
                        generation: generation.clone(),
                        seq: Some(seq),
                    },
                )),
                None => ProjectUpdateMessagePayload::Remove(Box::new(
                    ProjectUpdateMessagePayloadRemove {
                        subscription_id: subscription_id.clone(),
                        kind: Default::default(),
                        project_id: id.into(),
                        generation: generation.clone(),
                        seq: Some(seq),
                    },
                )),
            };
            let message = ProjectUpdateMessage {
                r#type: Default::default(),
                payload,
            };
            session(SessionOutboundMessage::ProjectUpdate(Box::new(message)))
        };
        subscriptions.into_iter().map(message).collect()
    }
}
