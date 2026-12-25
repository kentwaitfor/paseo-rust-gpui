//! The labels of a daemon, and which workspaces have them.

use std::sync::Arc;

use paseo_client::Failure;
use paseo_client::labels::{self, Labels};
use paseo_protocol::{
    SessionOutboundMessage, WorkspaceLabelColor, WorkspaceLabelDefinition,
    WorkspaceLabelListRequest,
};
use tokio::sync::Notify;

use crate::client::{Client, Event, Subscription};

/// The labels, for as long as somebody has this.
pub struct WorkspaceLabels {
    client: Client,
    events: Subscription<WorkspaceLabelListRequest>,
    labels: Labels,
    looks_again: LookAgain,
    has_ended: bool,
}

/// Lets [`WorkspaceLabels`] ask for what it may have missed.
#[derive(Clone, Default)]
pub struct LookAgain(Arc<Notify>);

impl LookAgain {
    pub fn ask(&self) {
        self.0.notify_one();
    }
}

impl WorkspaceLabels {
    pub fn all(&self) -> &[WorkspaceLabelDefinition] {
        self.labels.all()
    }

    pub fn looks_again(&self) -> LookAgain {
        self.looks_again.clone()
    }

    /// Waits until the daemon tells something. All that it told before still counts if it fails.
    /// `None` if the client is closed.
    pub async fn changed(&mut self) -> Option<Result<(), Failure>> {
        loop {
            let event = tokio::select! {
                event = self.events.next(), if !self.has_ended => event?,
                () = self.looks_again.0.notified() => return Some(self.ask().await),
            };
            match event {
                Ok(Event::Snapshot(answer)) => {
                    self.labels.take(&answer.payload);
                    return Some(Ok(()));
                }
                Ok(Event::Update(message)) => {
                    let SessionOutboundMessage::WorkspaceLabelUpdate(update) = &*message else {
                        continue;
                    };
                    if self.labels.hear(&update.payload) {
                        return Some(Ok(()));
                    }
                    return Some(self.ask().await);
                }
                Ok(Event::Bytes(_)) => {}
                Err(failure) => {
                    self.has_ended = true;
                    return Some(Err(failure));
                }
            }
        }
    }

    async fn ask(&mut self) -> Result<(), Failure> {
        let answer = self.client.ask(self.labels.question()).await?;
        self.labels.take(&answer.payload);
        Ok(())
    }
}

impl Client {
    /// Keeps the labels up to date, over all connections to come.
    pub fn workspace_labels(&self) -> WorkspaceLabels {
        WorkspaceLabels {
            client: self.clone(),
            events: self.subscribe(labels::follow()),
            labels: Labels::default(),
            looks_again: LookAgain::default(),
            has_ended: false,
        }
    }

    /// Gives a workspace a label, or takes it away. A new label is made with it.
    pub async fn label_workspace(
        &self,
        workspace: &str,
        label: WorkspaceLabelDefinition,
        is_assigned: bool,
    ) -> Result<(), Failure> {
        let asked = labels::assign(workspace, label, is_assigned);
        self.ask(asked).await.map(drop)
    }

    /// Gives a label another name or another color, for all workspaces that have it.
    pub async fn update_label(
        &self,
        name: &str,
        new_name: Option<String>,
        color: Option<WorkspaceLabelColor>,
    ) -> Result<(), Failure> {
        let asked = labels::update(name, new_name, color);
        self.ask(asked).await.map(drop)
    }

    /// Takes a label from all workspaces, and forgets it.
    pub async fn delete_label(&self, name: &str) -> Result<(), Failure> {
        self.ask(labels::delete(name)).await.map(drop)
    }

    /// How many workspaces have a label.
    pub async fn count_labelled(&self, name: &str) -> Result<u64, Failure> {
        let answer = self.ask(labels::inspect_delete(name)).await?;
        Ok(answer
            .payload
            .affected_workspace_count
            .try_into()
            .unwrap_or(0))
    }
}
