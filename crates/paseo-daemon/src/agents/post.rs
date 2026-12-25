//! Brings letters about other agents to an agent, through the queue of its messages.

use std::collections::HashSet;
use std::sync::{Arc, Weak};

use futures_util::FutureExt;
use futures_util::future::BoxFuture;
use paseo_core::agents::letters::Letter;

use super::{AgentError, Agents, Message};
use crate::adapters::uploads::Words;
use crate::followers::{Followers, Post};

/// Weak, because the task that sends the letters must not keep the agents.
impl Post for Weak<Agents> {
    fn send(&self, to: String, letter: Letter) -> BoxFuture<'static, Result<(), String>> {
        let agents = self.upgrade();
        async move {
            match agents {
                Some(agents) => agents.tell(&to, letter).await,
                None => Ok(()),
            }
            .map_err(|error| error.to_string())
        }
        .boxed()
    }

    fn awaits(&self, agent: String, others: usize) -> BoxFuture<'static, ()> {
        let agents = self.upgrade();
        async move {
            let Some(agents) = agents else { return };
            // It may be deleted by now.
            let Ok(live) = agents.find(&agent).await else {
                return;
            };
            let mut state = live.state.lock().await;
            if state.agent.awaits(others) {
                state.publish_agent();
            }
        }
        .boxed()
    }
}

impl Agents {
    /// Ends when the agent's provider has the letter. An agent that is gone or away gets none.
    async fn tell(&self, id: &str, letter: Letter) -> Result<(), AgentError> {
        let Ok(live) = self.find(id).await else {
            return Ok(());
        };
        let content = self.read_words(Words::from(&*letter.text)).await?;
        let message = Message {
            id: letter.id,
            content: Arc::new(content),
            fingerprint: None,
            sender: letter.sender,
            mode: None,
            target: None,
            answer: None,
        };
        live.tell(message).await
    }

    /// Starts to tell agents about the agents that they follow. Has to come before anything
    /// happens to an agent.
    pub async fn tell_followers(self: &Arc<Self>, server: String) -> Result<Followers, AgentError> {
        let known = self.storage.subscriptions.all()?;
        let followed: HashSet<_> = known.iter().map(|one| &*one.followed).collect();
        let live: Vec<_> = self.live.read().await.values().cloned().collect();
        let mut seen = Vec::with_capacity(live.len());
        for live in live {
            let mut state = live.state.lock().await;
            let is_followed = followed.contains(&*state.agent.id);
            seen.push(state.seen_now(is_followed)?);
        }
        let storage = Arc::clone(&self.storage);
        let post = Arc::new(Arc::downgrade(self));
        Ok(Followers::start(
            seen,
            server,
            storage,
            &self.updates,
            post,
        )?)
    }
}
