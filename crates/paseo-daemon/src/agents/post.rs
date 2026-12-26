//! Brings letters about other agents to an agent, through the queue of its messages.

use std::collections::HashSet;
use std::sync::{Arc, Weak};

use futures_util::FutureExt;
use futures_util::future::BoxFuture;
use paseo_core::agents::letters::{Letter, Sender};
use paseo_core::agents::news::End;
use paseo_core::agents::{Errands, Going};
use tokio::sync::mpsc;

use super::{AgentError, Agents, Message, When};
use crate::adapters::uploads::Words;
use crate::followers::{Followers, Post};
use crate::schedules::{self, Schedules};
use crate::updates::Update;
use crate::watches::{Audience, Watches};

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
            live.state.lock().await.awaits(others);
        }
        .boxed()
    }
}

impl Audience for Weak<Agents> {
    fn is_active(&self, agent: String) -> BoxFuture<'static, bool> {
        let agents = self.upgrade();
        async move {
            let Some(agents) = agents else { return false };
            let agent = agents.get(&agent).await;
            agent.is_ok_and(|agent| agent.archived_at.is_none())
        }
        .boxed()
    }

    fn send(&self, to: String, letter: Letter) -> BoxFuture<'static, Result<(), String>> {
        let agents = self.upgrade();
        async move {
            let agents = agents.ok_or("The daemon ends")?;
            let Letter { id, sender, text } = letter;
            let sent = agents.send_in_mode(&to, &*text, sender, Some(&id), When::Next, None);
            sent.await.map(drop).map_err(|error| error.to_string())
        }
        .boxed()
    }

    fn take_back(
        &self,
        agent: String,
        urls: HashSet<String>,
    ) -> BoxFuture<'static, Option<String>> {
        let agents = self.upgrade();
        async move {
            let live = agents?.find(&agent).await.ok()?;
            let waiting = live.state.lock().await.waiting();
            let mut first = None;
            for (id, sender) in waiting {
                let Some(Sender::ChangeRequest(url)) = sender.filter(
                    |sender| matches!(sender, Sender::ChangeRequest(url) if urls.contains(url)),
                ) else {
                    continue;
                };
                match live.withdraw(&id).await {
                    Ok(Ok(_)) => drop(first.get_or_insert(url)),
                    // The provider is getting it already.
                    Ok(Err(_)) => {}
                    Err(error) => tracing::warn!(%error, "old news stays in the queue"),
                }
            }
            first
        }
        .boxed()
    }

    fn show(&self, agent: String, all: Vec<Going>) -> BoxFuture<'static, ()> {
        let agents = self.upgrade();
        async move {
            let Some(agents) = agents else { return };
            // It may be deleted by now.
            if let Ok(live) = agents.find(&agent).await {
                live.state.lock().await.has_errands(Errands::Watches, all);
            }
        }
        .boxed()
    }
}

impl schedules::Audience for Weak<Agents> {
    fn is_active(&self, agent: String) -> BoxFuture<'static, bool> {
        Audience::is_active(self, agent)
    }

    fn show(&self, agent: String, all: Vec<Going>) -> BoxFuture<'static, ()> {
        let agents = self.upgrade();
        async move {
            let Some(agents) = agents else { return };
            // It may be deleted by now.
            if let Ok(live) = agents.find(&agent).await {
                live.state
                    .lock()
                    .await
                    .has_errands(Errands::Heartbeats, all);
            }
        }
        .boxed()
    }
}

impl Agents {
    /// Ends the heartbeats of agents that are archived from now on. Those of a deleted agent end at their next run.
    pub fn end_heartbeats(&self, schedules: &Arc<Schedules>) {
        let (gone, mut all) = mpsc::unbounded_channel();
        self.updates.listen(move |update| match &**update {
            Update::Left(departure) if departure.end == End::Archived => {
                gone.send(departure.agent.clone()).is_ok()
            }
            _ => true,
        });
        let schedules = Arc::clone(schedules);
        tokio::spawn(async move {
            while let Some(agent) = all.recv().await {
                schedules.end_for(&agent).await;
            }
        });
    }

    /// Ends the watches of agents that are archived or deleted from now on.
    pub fn forget_watches(&self, watches: &Arc<Watches>) {
        let (gone, mut all) = mpsc::unbounded_channel();
        self.updates.listen(move |update| match &**update {
            Update::Left(departure) => gone.send(departure.agent.clone()).is_ok(),
            _ => true,
        });
        let watches = Arc::clone(watches);
        tokio::spawn(async move {
            while let Some(agent) = all.recv().await {
                watches.forget(&agent).await;
            }
        });
    }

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
            is_named_by_provider: false,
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
