//! The labels of workspaces over the connection.

use std::rc::Rc;

use gpui::Task;
use paseo_network::WorkspaceLabels;
use paseo_screens::{Answer, LabelsWorkspaces};
use paseo_workspaces::Assignment;

use crate::daemon::{Connected, Shared};
use crate::say;

impl LabelsWorkspaces for Shared {
    fn label_workspace(&self, workspace: &str, own: &Assignment) -> Answer<()> {
        let (client, looks_again) = (self.client.clone(), self.looks_again.clone());
        let (workspace, label) = (workspace.to_owned(), (&own.label).into());
        let is_assigned = own.is_assigned;
        Box::pin(async move {
            let done = client.label_workspace(&workspace, label, is_assigned).await;
            if done.is_err() {
                // Something may have changed that nobody told.
                looks_again.ask();
            }
            done
        })
    }
}

impl Connected {
    /// Tells the screens which labels there are, until the task is dropped.
    pub(crate) fn follow_labels(self: &Rc<Self>, mut labels: WorkspaceLabels) -> Task<()> {
        let own = Rc::downgrade(self);
        self.cx.spawn(async move |cx| {
            while let Some(told) = labels.changed().await {
                let Some(own) = own.upgrade() else { break };
                if let Err(why) = &told {
                    say(&format!("The daemon did not tell its labels: {why}"));
                }
                if let Some(screens) = own.screens.get() {
                    // There may be no window any more.
                    let _ = screens.update_in(cx, |screens, window, cx| {
                        screens.follow_labels(labels.all(), told.is_err(), window, cx);
                    });
                }
            }
        })
    }
}
