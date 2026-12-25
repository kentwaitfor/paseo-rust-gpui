//! Archives workspaces after their pull requests were merged, if the user wants that and nothing would be lost.

use std::collections::HashSet;
use std::sync::Arc;

use paseo_core::git::Upstream;
use paseo_core::pull_requests::{Merges, PullRequest};
use paseo_core::workspaces::Workspace;
use tokio::sync::mpsc;
use tokio::task::JoinSet;

use super::Daemon;
use super::lanes::Ended;
use super::workspace_requests::{By, Put, Warn, put_away, summary};
use crate::adapters::git::{self, Report};
use crate::updates::Update;

/// Runs until the daemon ends.
pub async fn keep(daemon: Arc<Daemon>) {
    let mut news = listen(&daemon);
    let mut merges = Merges::default();
    // Folders in which work goes on because of a merge.
    let mut busy = HashSet::new();
    let mut reading = JoinSet::new();
    let mut archiving = JoinSet::new();
    loop {
        tokio::select! {
            folder = news.recv() => {
                let Some(folder) = folder else { return };
                let Some(merged) = merged(&daemon, &mut merges, &folder) else { continue };
                if busy.insert(folder.clone()) {
                    let daemon = Arc::clone(&daemon);
                    reading.spawn(async move {
                        let fresh = fresh(&daemon, &folder).await;
                        (folder, merged, fresh)
                    });
                }
            }
            Some(read) = reading.join_next() => {
                let Ok((folder, url, fresh)) = read else {
                    // It panicked, and does not say which folder it was about.
                    busy.clear();
                    continue;
                };
                let same = match fresh {
                    Fresh::Merged(now) if now.url == url && merges.is_waiting(&folder, &url) => now,
                    Fresh::Unread => {
                        busy.remove(&folder);
                        continue;
                    }
                    _ => {
                        if merges.is_waiting(&folder, &url) {
                            merges.forget(&folder);
                        }
                        busy.remove(&folder);
                        continue;
                    }
                };
                let daemon = Arc::clone(&daemon);
                archiving.spawn(async move {
                    archive_all(&daemon, &folder, &same).await;
                    folder
                });
            }
            Some(done) = archiving.join_next() => match done {
                Ok(folder) => { busy.remove(&folder); }
                Err(_) => busy.clear(),
            }
        }
    }
}

/// The folders whose repositories are not as before, or about which a code host says something else.
fn listen(daemon: &Daemon) -> mpsc::UnboundedReceiver<String> {
    let (tell, news) = mpsc::unbounded_channel();
    daemon.updates.listen(move |update| match &**update {
        Update::Checkout(folder) => tell.send(folder.clone()).is_ok(),
        _ => !tell.is_closed(),
    });
    news
}

/// The address of the pull request if it was merged since it was seen open.
fn merged(daemon: &Daemon, merges: &mut Merges, folder: &str) -> Option<String> {
    let report = daemon.workspaces.state_of(folder);
    let Some(report) = report.filter(|_| daemon.settings.archives_after_merge()) else {
        merges.forget(folder);
        return None;
    };
    // Without an answer about this commit, the next one counts.
    let said = daemon.code_hosts.known(folder, &report)?;
    let was_merged = merges.see(folder, said.pull_request.as_ref());
    said.pull_request
        .filter(|_| was_merged)
        .map(|request| request.url)
}

/// What a folder is like after a merge. Work can have gone on since.
enum Fresh {
    Unread,
    /// The pull request is not a merged one after all.
    Other,
    Merged(Box<Merged>),
}

struct Merged {
    url: String,
    /// The folder has nothing but what was merged.
    is_all: bool,
}

async fn fresh(daemon: &Daemon, folder: &str) -> Fresh {
    let report = match daemon.workspaces.repository(folder).await {
        Ok(Some(report)) => report,
        Ok(None) => return Fresh::Other,
        Err(error) => {
            tracing::warn!(%error, folder, "cannot see what a merge leaves behind");
            return Fresh::Unread;
        }
    };
    let said = daemon.code_hosts.ask_again(folder, &report).await;
    match said.pull_request {
        Some(request) if request.is_merged => Fresh::Merged(Box::new(Merged {
            is_all: said.error.is_none() && has_nothing_else(&report, &request),
            url: request.url,
        })),
        _ => Fresh::Other,
    }
}

/// Whether everything in a checkout is in this pull request, and the other way round.
fn has_nothing_else(checkout: &Report, request: &PullRequest) -> bool {
    let commit = checkout.search.as_ref().and_then(|it| it.commit.as_ref());
    let is_pushed = match &checkout.upstream {
        Upstream::Tracked { distance, .. } => distance.ahead == 0 && distance.behind == 0,
        // Many hosts delete the branch after the merge.
        Upstream::Gone | Upstream::None | Upstream::Unknown => true,
    };
    commit.is_some() && commit == request.commit.as_ref() && !checkout.dirty && is_pushed
}

async fn archive_all(daemon: &Arc<Daemon>, folder: &str, merged: &Merged) {
    // Only a worktree that Paseo made is archived by itself.
    if !merged.is_all || !git::is_made(folder, daemon.workspaces.all_worktrees()) {
        return;
    }
    let places = daemon.workspaces.places().await;
    for id in places.in_folder(folder) {
        let found = daemon.workspaces.find(id).await;
        let known = found.and_then(|it| it.workspace.auto_archived_change_request_url);
        // The user brought it back after this merge.
        if known.as_ref() == Some(&merged.url) {
            continue;
        }
        let by = By::Merge(merged.url.clone());
        match put_away(daemon, id, false, Warn::Except(None), by).await {
            Ended::Away(Put::Away { .. }) => {
                tracing::info!(workspace = id, folder, "archived a workspace after a merge");
            }
            Ended::Away(Put::Blocked(warnings)) => {
                let why = summary(&warnings).unwrap_or_default();
                tracing::info!(why, workspace = id, "a merged workspace stays");
            }
            Ended::Canceled(_) => {}
            Ended::Failed(error) => {
                tracing::warn!(error, workspace = id, "a merged workspace was not archived");
            }
        }
    }
}

/// Before an archived workspace comes back: if its pull request is merged by now, it is not archived again for that.
pub async fn note_again(daemon: &Daemon, workspace: &Workspace) {
    let Fresh::Merged(merged) = fresh(daemon, &workspace.cwd).await else {
        return;
    };
    let noted = daemon
        .workspaces
        .note_merge(&workspace.workspace_id, &merged.url);
    if let Err(error) = noted.await {
        tracing::warn!(%error, "a workspace may be archived again after its merge");
    }
}
