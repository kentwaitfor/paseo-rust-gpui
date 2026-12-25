//! Goes on after a restart with the turns that the end of the daemon cut short.

use std::collections::HashSet;
use std::sync::Arc;

use paseo_core::agents::{Agent, Status, Visibility};
use uuid::Uuid;

use super::{Agents, Message};
use crate::adapters::uploads::Content;

impl Agents {
    /// Gives every agent whose turn was cut short one turn with `prompt`, or lets it be without
    /// one. Returns before their providers are open. `workspaces` are those that the user did not
    /// archive.
    pub async fn go_on(&self, prompt: Option<&str>, workspaces: &HashSet<String>) {
        for live in self.live.read().await.values() {
            let agent = live.state.lock().await.agent.clone();
            let prompt = prompt.filter(|_| may_go_on(&agent, workspaces));
            live.settle_interrupted(prompt.is_some()).await;
            let Some(prompt) = prompt else { continue };
            let content = Arc::new(Content {
                text: prompt.into(),
                // Word for word as the user set it, with its line breaks.
                prompt: prompt.into(),
                attached: vec![],
                pictures: vec![],
                inline: 0,
            });
            let message = Message {
                id: Uuid::new_v4().to_string(),
                content,
                fingerprint: None,
                sender: None,
                mode: None,
                target: None,
                answer: None,
            };
            let live = Arc::clone(live);
            tokio::spawn(async move {
                if let Err(error) = live.resume(message).await {
                    tracing::error!(%error, agent = agent.id, "the agent does not go on");
                }
            });
        }
    }

    /// Remembers which agents are in the middle of a turn, before the daemon ends it.
    pub async fn note_interrupted(&self) {
        for live in self.live.read().await.values() {
            let mut state = live.state.lock().await;
            if state.agent.status() == Status::Running {
                state.agent.interrupted = true;
            }
        }
    }
}

fn may_go_on(agent: &Agent, workspaces: &HashSet<String>) -> bool {
    let workspace = agent.workspace_id.as_ref();
    agent.interrupted
        && agent.archived_at.is_none()
        && agent.visibility != Visibility::Internal
        && workspace.is_none_or(|workspace| workspaces.contains(workspace))
}
