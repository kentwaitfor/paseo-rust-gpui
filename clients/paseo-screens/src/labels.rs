//! The labels of the workspaces in the list.

use gpui::{Context, Window};
use paseo_client::Failure;
use paseo_protocol::WorkspaceLabelDefinition;
use paseo_ui::toast::{self, Toast};
use paseo_workspaces::{
    Access, Assignment, Catalog, Choice, Choosing, HostId, LabelChange, LabelName, Workspace,
    WorkspaceKey,
};

use crate::daemon::Answer;
use crate::hosts::HostState;
use crate::screens::Screens;

/// What came of it is in the directory, and a new label comes to [`Screens::follow_labels`] too.
pub trait LabelsWorkspaces {
    /// Gives a workspace a label, or takes it away.
    fn label_workspace(&self, workspace: &str, own: &Assignment) -> Answer<()>;
    /// Changes a label for all workspaces that have it.
    fn update_label(&self, change: &LabelChange) -> Answer<()>;
    /// Takes a label from all workspaces, and forgets it.
    fn delete_label(&self, label: &LabelName) -> Answer<()>;
    /// How many workspaces have a label.
    fn count_labelled(&self, label: &LabelName) -> Answer<u64>;
}

/// What the daemon said last of its labels.
#[derive(Debug, Default)]
pub(crate) struct Labels {
    said: Vec<WorkspaceLabelDefinition>,
    has_failed: bool,
    /// The daemon has said something.
    has_told: bool,
}

impl Screens {
    /// Takes over the labels that the daemon has. If it could not tell them, these are the ones
    /// that it told before.
    pub fn follow_labels(
        &mut self,
        host: &HostId,
        said: &[WorkspaceLabelDefinition],
        has_failed: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(own) = self.hosts.at_mut(host) {
            own.labels = Labels {
                said: said.to_vec(),
                has_failed,
                has_told: true,
            };
        }
        self.show(window, cx);
    }

    /// The labels of the daemon that the user is at.
    pub(crate) fn catalog(&self) -> Catalog {
        let own = self.host().and_then(|host| self.hosts.at(&host));
        own.map_or_else(HostState::no_labels, HostState::catalog)
    }

    /// The labels that a workspace can have, unless its daemon is away.
    pub(crate) fn label_choices(&self, own: &Workspace) -> Vec<Choice> {
        let host = self.hosts.at(&own.key.host);
        let labels = |host: &HostState| Choosing::default().choices(&host.catalog(), &own.labels);
        host.map(labels).unwrap_or_default()
    }

    /// Without the menu of its row, so the user hears only what went wrong.
    pub(crate) fn label_quietly(
        &self,
        key: &WorkspaceKey,
        own: &Assignment,
        cx: &mut Context<Self>,
    ) {
        let Some(daemon) = self.hosts.daemon(&key.host) else {
            return;
        };
        let done = daemon.label_workspace(&key.id, own);
        cx.spawn(async move |_, cx| {
            if let Err(why) = done.await {
                cx.update(|cx| toast::show(Toast::error(reason(&why)), cx));
            }
        })
        .detach();
    }

    pub(crate) fn label(
        &self,
        key: &WorkspaceKey,
        own: &Assignment,
        window: &Window,
        cx: &Context<Self>,
    ) {
        let Some(daemon) = self.hosts.daemon(&key.host) else {
            return;
        };
        let done = daemon.label_workspace(&key.id, own);
        let (key, own) = (key.clone(), own.clone());
        cx.spawn_in(window, async move |screens, cx| {
            let outcome = done.await.map_err(|why| reason(&why));
            let _ = screens.update_in(cx, |screens, window, cx| {
                screens.list.update(cx, |list, cx| {
                    list.labelled(&key, &own, outcome, window, cx);
                });
            });
        })
        .detach();
    }
}

impl HostState {
    /// Those of a daemon that is not there.
    pub(crate) fn no_labels() -> Catalog {
        Catalog::new(&[], Access::Offline)
    }

    pub(crate) fn catalog(&self) -> Catalog {
        let own = &self.labels;
        let access = if !self.told.is_connected {
            Access::Offline
        } else if !self.told.has_labels {
            Access::Unsupported
        } else if own.has_told {
            Access::Online {
                has_failed: own.has_failed,
            }
        } else {
            Access::Offline
        };
        Catalog::new(&own.said, access)
    }
}

/// Unlike a message at the edge of the window, it does not name the request.
pub(crate) fn reason(why: &Failure) -> String {
    let reason = match why {
        Failure::Refused { error, .. } => error.trim().to_owned(),
        other => other.to_string(),
    };
    match reason.is_empty() {
        true => "Unable to update label".into(),
        false => reason,
    }
}
