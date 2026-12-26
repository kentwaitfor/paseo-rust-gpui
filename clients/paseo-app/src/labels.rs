//! The labels of workspaces over the connection.

use std::rc::Rc;

use gpui::Task;
use paseo_network::WorkspaceLabels;
use paseo_screens::{Answer, LabelsWorkspaces};
use paseo_workspaces::{Assignment, LabelChange, LabelName};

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

    fn update_label(&self, change: &LabelChange) -> Answer<()> {
        let (client, looks_again) = (self.client.clone(), self.looks_again.clone());
        let label = change.label.as_str().to_owned();
        let name = change
            .new_name
            .as_ref()
            .map(|name| name.as_str().to_owned());
        let color = change.new_color.map(Into::into);
        Box::pin(async move {
            let done = client.update_label(&label, name, color).await;
            if done.is_err() {
                looks_again.ask();
            }
            done
        })
    }

    fn delete_label(&self, label: &LabelName) -> Answer<()> {
        let (client, looks_again) = (self.client.clone(), self.looks_again.clone());
        let label = label.as_str().to_owned();
        Box::pin(async move {
            let done = client.delete_label(&label).await;
            if done.is_err() {
                looks_again.ask();
            }
            done
        })
    }

    fn count_labelled(&self, label: &LabelName) -> Answer<u64> {
        let (client, looks_again) = (self.client.clone(), self.looks_again.clone());
        let label = label.as_str().to_owned();
        Box::pin(async move {
            let done = client.count_labelled(&label).await;
            if done.is_err() {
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
                        screens.follow_labels(&own.host, labels.all(), told.is_err(), window, cx);
                    });
                }
            }
        })
    }
}
