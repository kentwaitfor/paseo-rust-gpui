//! Reads a repository and its pull request again after an agent did something with the remote.

use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;

use paseo_core::git::reaches_out;
use paseo_core::timeline::{Item, ToolStatus};
use tokio::sync::mpsc;
use tokio::time::{Instant, sleep_until};

use super::Daemon;
use crate::updates::{News, Update};

/// An agent often runs several such commands, one right after another.
const QUIET: Duration = Duration::from_secs(1);

/// Runs until the daemon ends.
pub async fn follow(daemon: Arc<Daemon>) {
    let (sender, mut agents) = mpsc::unbounded_channel();
    daemon.updates.listen(move |update| match &**update {
        Update::Stream(stream) if is_about_a_remote(&stream.news) => {
            sender.send(stream.agent.clone()).is_ok()
        }
        _ => true,
    });
    let mut due: HashMap<String, Instant> = HashMap::new();
    loop {
        let next = due.iter().min_by_key(|(_, at)| **at);
        let next = next.map(|(folder, at)| (folder.clone(), *at));
        tokio::select! {
            agent = agents.recv() => {
                let Some(agent) = agent else { return };
                if let Ok(agent) = daemon.agents.get(&agent).await {
                    due.insert(daemon.workspaces.absolute(&agent.cwd), Instant::now() + QUIET);
                }
            }
            Some(folder) = async {
                let (folder, at) = next?;
                sleep_until(at).await;
                Some(folder)
            } => {
                due.remove(&folder);
                let daemon = Arc::clone(&daemon);
                tokio::spawn(async move { read_again(&daemon, &folder).await });
            }
        }
    }
}

fn is_about_a_remote(news: &News) -> bool {
    let News::Row {
        item: Item::ToolCall(call),
        ..
    } = news
    else {
        return false;
    };
    call.status == ToolStatus::Completed
        && call.detail["type"] == "shell"
        && call.detail["command"].as_str().is_some_and(reaches_out)
}

async fn read_again(daemon: &Daemon, folder: &str) {
    daemon.code_hosts.forget(folder);
    if daemon.screens.looks().is_empty() {
        // Whoever comes next gets it as it is then.
        daemon.workspaces.forget_state(folder);
        return;
    }
    if daemon.workspaces.state_of(folder).is_none() {
        return;
    }
    daemon.workspaces.read_after_command(folder).await;
    if let Some(report) = daemon.workspaces.state_of(folder) {
        daemon.code_hosts.ask_again(folder, &report).await;
    }
}
