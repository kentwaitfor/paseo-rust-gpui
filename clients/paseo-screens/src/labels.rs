//! The labels of the workspaces in the list.

use gpui::{Context, Window};
use paseo_client::Failure;
use paseo_protocol::WorkspaceLabelDefinition;
use paseo_ui::toast::{self, Toast};
use paseo_workspaces::{Access, Assignment, Catalog, LabelChange, LabelName, WorkspaceKey};
use paseo_workspaces::{Choice, Choosing, Workspace};

use crate::daemon::Answer;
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
        said: &[WorkspaceLabelDefinition],
        has_failed: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.workspace_labels = Labels {
            said: said.to_vec(),
            has_failed,
            has_told: true,
        };
        self.show(window, cx);
    }

    pub(crate) fn catalog(&self) -> Catalog {
        let own = &self.workspace_labels;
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

    /// The labels that a workspace can have, unless the daemon is away.
    pub(crate) fn label_choices(&self, own: &Workspace) -> Vec<Choice> {
        Choosing::default().choices(&self.catalog(), &own.labels)
    }

    /// Without the menu of its row, so the user hears only what went wrong.
    pub(crate) fn label_quietly(
        &self,
        key: &WorkspaceKey,
        own: &Assignment,
        cx: &mut Context<Self>,
    ) {
        let done = self.daemon.label_workspace(&key.id, own);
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
        let done = self.daemon.label_workspace(&key.id, own);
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
