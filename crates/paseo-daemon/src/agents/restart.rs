//! Goes on after a restart with the turns that the end of the daemon cut short.

use std::collections::HashSet;
use std::sync::Arc;

use paseo_core::agents::news::End;
use paseo_core::agents::{Agent, Status, Visibility};
use uuid::Uuid;

use super::live::lock;
use super::{AgentError, Agents, Message};
use crate::adapters::storage::WaitingMessage;
use crate::adapters::uploads::Content;
use crate::updates::{Departure, Update};

impl Agents {
    /// Takes the messages that the agent must not get any more out of its queue, and returns the
    /// others.
    pub(super) fn wanted(
        &self,
        agent: &Agent,
        messages: Vec<WaitingMessage>,
    ) -> Result<Vec<WaitingMessage>, AgentError> {
        let dropped = self.storage.records.dropped_messages(&agent.id);
        let away = agent.archived_at.is_some();
        let (gone, wanted): (Vec<_>, Vec<_>) = messages
            .into_iter()
            .partition(|message| dropped.contains(&message.id) || (away && !message.brings_back));
        if gone.is_empty() {
            return Ok(wanted);
        }
        let ids: Vec<_> = gone.iter().map(|message| &*message.id).collect();
        self.storage.waiting.remove(&agent.id, &ids)?;
        let ids: Vec<_> = ids.into_iter().map(str::to_owned).collect();
        self.storage.records.forget_dropped(&agent.id, &ids)?;
        // Whoever wrote the dropped ones knows that already.
        let news = gone
            .into_iter()
            .filter(|message| !dropped.contains(&message.id));
        self.stray(agent.id.clone(), agent.title.clone(), End::Archived, news);
        Ok(wanted)
    }

    pub(super) fn stray(
        &self,
        agent: String,
        title: Option<String>,
        end: End,
        messages: impl IntoIterator<Item = WaitingMessage>,
    ) {
        let missed = messages
            .into_iter()
            .map(|message| (message.id, message.sender));
        lock(&self.strays).push(Departure {
            agent,
            title,
            end,
            by: None,
            worked: false,
            missed: missed.collect(),
        });
    }

    fn tell_of_strays(&self) {
        for stray in std::mem::take(&mut *lock(&self.strays)) {
            self.updates.publish(Update::Missed(Box::new(stray)));
        }
    }

    /// Gives every agent whose turn was cut short one turn with `prompt`, or lets it be without
    /// one. Returns before their providers are open. `workspaces` are those that the user did not
    /// archive.
    pub async fn go_on(&self, prompt: Option<&str>, workspaces: &HashSet<String>) {
        self.tell_of_strays();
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
                is_named_by_provider: false,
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
