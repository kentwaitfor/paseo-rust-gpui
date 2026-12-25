//! What the page for a new workspace gets from the daemon.

use gpui::{App, Task};
use paseo_client::Failure;
use paseo_client::checkouts::Git;
use paseo_client::checkouts::branches::BranchDetail;
use paseo_client::creation::NewWorkspace;
use paseo_client::references::{Found, readable};
use paseo_hosts::{Direct, Host};
use paseo_network::Client;
use paseo_protocol::{CheckoutWorktree, CreationSnapshotWorkspace};
use paseo_screens::{Answer, Hear, Machine, Workspaces};
use paseo_settings_view::icon_of;

use crate::daemon::{Shared, machine};

impl Workspaces for Shared {
    fn make_workspace(
        &self,
        mut new: NewWorkspace,
        mut ready: Hear<CreationSnapshotWorkspace>,
        cx: &mut App,
    ) -> Task<Result<Option<String>, Failure>> {
        let client = self.client.clone();
        if let Some(agent) = &mut new.agent {
            let server = client.status().server;
            let attachments = std::mem::take(&mut agent.prompt.attachments).into_iter();
            let attachments = attachments.map(|one| readable(one, server.as_deref()));
            agent.prompt.attachments = attachments.collect();
        }
        cx.spawn(async move |cx| {
            let ready = |workspace: &CreationSnapshotWorkspace| {
                cx.update(|cx| ready(workspace.clone(), cx));
            };
            let made = client.create_workspace(new, ready).await?;
            Ok(made.agent.map(|agent| agent.id))
        })
    }

    fn follow_git(&self, folder: &str, mut hear: Hear<Option<Git>>, cx: &mut App) -> Task<()> {
        let mut status = self.client.checkout(folder).status();
        cx.spawn(async move |cx| {
            let mut next = Some(status.shown());
            while let Some(shown) = next {
                if let Some(status) = shown.value {
                    cx.update(|cx| hear(status.git.clone(), cx));
                }
                next = status.changed().await;
            }
        })
    }

    fn list_branches(&self, folder: &str, text: &str) -> Answer<Vec<BranchDetail>> {
        let (checkout, text) = (self.client.checkout(folder), text.to_owned());
        Box::pin(async move { checkout.branch_details(&text).await })
    }

    fn search_changes(&self, folder: &str, text: &str) -> Answer<Vec<Found>> {
        let client = self.client.clone();
        let (folder, text) = (folder.to_owned(), text.to_owned());
        Box::pin(async move { client.search_changes(&folder, &text).await })
    }

    fn list_worktrees(&self, folder: &str) -> Answer<Vec<CheckoutWorktree>> {
        let checkout = self.client.checkout(folder);
        Box::pin(async move { checkout.worktrees().await })
    }
}

/// How the user tells this daemon from others. `host` is what the app keeps of it.
pub(crate) fn describe(client: &Client, host: Option<&Host>, connection: &Direct) -> Machine {
    let status = client.status();
    let hostname = status
        .server
        .as_deref()
        .and_then(|server| server.hostname.as_deref());
    let look = host.map(Host::appearance).cloned().unwrap_or_default();
    Machine {
        label: host
            .map(Host::label)
            .or(hostname)
            .unwrap_or_default()
            .to_owned(),
        icon: Some(icon_of(look.machine_or(machine(&status)))),
        address: Some(short(&connection.endpoint.to_string())),
    }
}

/// Without a port that a browser leaves out, too.
fn short(address: &str) -> String {
    let short = [":443", ":80"].iter();
    let mut short = short.filter_map(|port| address.strip_suffix(port));
    short.next().unwrap_or(address).to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_usual_port_is_left_out() {
        assert_eq!(short("box.example.com:443"), "box.example.com");
        assert_eq!(short("box.example.com:80"), "box.example.com");
        assert_eq!(short("127.0.0.1:6869"), "127.0.0.1:6869");
        assert_eq!(short("[::1]:80"), "[::1]");
    }
}
