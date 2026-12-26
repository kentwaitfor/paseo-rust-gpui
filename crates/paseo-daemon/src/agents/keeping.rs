//! What a user does with an agent besides giving it work: finding, naming, archiving and
//! deleting it.

use std::collections::HashSet;
use std::sync::Arc;

use futures_util::future::join_all;
use paseo_core::agents::news::End;
use paseo_core::agents::{Agent, Visibility, is_full_id, named, patch};
use serde_json::{Map, Value};

use super::live::{Away, Live, Refreshed};
use super::{AgentError, Agents, Snapshot, in_background, now, now_after};
use crate::updates::Update;

impl Agents {
    /// The id of the agent that somebody means by an id, the start of one, or a title.
    pub async fn named(&self, text: &str) -> Result<String, AgentError> {
        let text = text.trim();
        if self.exists(text).await {
            return Ok(text.into());
        }
        // Internal agents are only found by their whole id.
        let mut agents: Vec<_> = self.all(true).await.into_iter().collect();
        agents.sort_by(|a, b| (&a.created_at, &a.id).cmp(&(&b.created_at, &b.id)));
        let agents: Vec<_> = agents
            .into_iter()
            .map(|one| (one.id.clone(), one.title.clone()))
            .collect();
        Ok(named(text, &agents)?)
    }

    /// Gives an agent a new title, or changes some of its labels. A label that is `null` goes.
    /// Returns when that is on the disk.
    pub async fn describe(
        &self,
        id: &str,
        title: Option<&str>,
        labels: &Map<String, Value>,
    ) -> Result<(), AgentError> {
        let live = self.find(id).await?;
        let mut state = live.state.lock().await;
        let agent = &mut state.agent;
        if let Some(title) = title {
            agent.title = Some(title.into());
        }
        patch(&mut agent.labels, labels);
        agent.updated_at = now_after(&agent.updated_at);
        state.publish_agent();
        drop(state);
        live.saved().await
    }

    /// Changes the notes that others keep on an agent. A note that is `null` goes. Returns all of
    /// them when they are on the disk.
    pub async fn note(
        &self,
        id: &str,
        notes: &Map<String, Value>,
    ) -> Result<Map<String, Value>, AgentError> {
        let live = self.find(id).await?;
        let mut state = live.state.lock().await;
        let agent = &mut state.agent;
        patch(&mut agent.metadata, notes);
        agent.updated_at = now_after(&agent.updated_at);
        let notes = agent.metadata.clone();
        state.publish_agent();
        drop(state);
        live.saved().await?;
        Ok(notes)
    }

    /// Gives an agent its first workspace. For the user nothing happened to the agent.
    pub async fn move_in(&self, id: &str, workspace: String) -> Result<(), AgentError> {
        let live = self.find(id).await?;
        let mut state = live.state.lock().await;
        state.agent.workspace_id = Some(workspace);
        state.publish_agent();
        Ok(())
    }

    /// Makes an agent independent of the one that it works for.
    pub async fn detach(&self, id: &str) -> Result<(), AgentError> {
        let live = self.find(id).await?;
        let parent = detach(&live).await;
        // Its helpers count for the workspace of the agent at the top.
        if let Some(parent) = parent
            && let Some(workspace) = self.workspace_of_top(parent).await
        {
            self.updates.publish(Update::Workspace(workspace));
        }
        Ok(())
    }

    async fn workspace_of_top(&self, mut id: String) -> Option<String> {
        let mut seen = HashSet::new();
        while seen.insert(id.clone()) {
            let agent = self.get(&id).await.ok()?;
            if agent.archived_at.is_some() {
                return None;
            }
            match agent.parent() {
                Some(parent) => id = parent.into(),
                None => return agent.workspace_id,
            }
        }
        None
    }

    /// Ends an agent's work and puts it away, with the agents that only work for it. Returns
    /// since when it is away.
    pub async fn archive(&self, id: &str) -> Result<String, AgentError> {
        self.archive_at(id, &now(), None, Away::Itself).await
    }

    /// Like [`Agents::archive`], when another agent does it.
    pub async fn archive_by(&self, id: &str, by: Option<&str>) -> Result<String, AgentError> {
        self.archive_at(id, &now(), by, Away::Itself).await
    }

    /// Archives everything that works in a workspace, internal agents too.
    pub async fn archive_all(&self, workspace: &str, at: &str) -> Vec<String> {
        let agents = self.also_internal().await.into_iter();
        let here = agents.filter(|agent| {
            agent.archived_at.is_none() && agent.workspace_id.as_deref() == Some(workspace)
        });
        let archived = here.map(|agent| async move {
            let archived = self.archive_at(&agent.id, at, None, Away::WithOther).await;
            archived.map(|_| agent.id.clone())
        });
        let mut ids = vec![];
        for archived in join_all(archived).await {
            match archived {
                Ok(id) => ids.push(id),
                Err(error) => {
                    tracing::warn!(%error, workspace, "an agent was not archived with its workspace");
                }
            }
        }
        ids
    }

    async fn archive_at(
        &self,
        id: &str,
        at: &str,
        by: Option<&str>,
        away: Away,
    ) -> Result<String, AgentError> {
        let found = self.live.read().await.get(id).cloned();
        let live = found.ok_or_else(|| match is_full_id(id) {
            true => AgentError::UnknownAgent(id.into()),
            false => AgentError::NoId,
        })?;
        let at = live.archive(at, by, away).await;
        let mut parents = vec![live.state.lock().await.agent.clone()];
        while let Some(parent) = parents.pop() {
            for (helper, live) in self.helpers(&parent).await {
                if helper.outlives(&parent) {
                    detach(&live).await;
                } else {
                    live.archive(&at, None, Away::WithOther).await;
                    parents.push(helper);
                }
            }
        }
        Ok(at)
    }

    /// The agents that work for this one and are not archived.
    async fn helpers(&self, parent: &Agent) -> Vec<(Snapshot, Arc<Live>)> {
        let live: Vec<_> = self.live.read().await.values().cloned().collect();
        let mut helpers = vec![];
        for live in live {
            let agent = live.state.lock().await.agent.clone();
            if agent.archived_at.is_none() && agent.parent() == Some(&parent.id) {
                helpers.push((agent, live));
            }
        }
        helpers
    }

    /// Brings an archived agent back. Its provider starts with the next message.
    pub async fn unarchive(&self, id: &str) -> Result<(), AgentError> {
        let found = self.live.read().await.get(id).cloned();
        let live = found.ok_or_else(|| AgentError::UnknownAgent(id.into()))?;
        live.unarchive().await
    }

    /// Brings back the agents that were archived with their workspace. `by_older` is for a workspace
    /// that an older version may have archived.
    pub async fn unarchive_all(&self, workspace: &str, since: &str, by_older: bool) {
        let agents = self.also_internal().await.into_iter();
        let here: Vec<_> = agents
            .filter(|agent| agent.workspace_id.as_deref() == Some(workspace))
            .filter_map(|agent| Some((agent.id.clone(), agent.archived_at.clone()?)))
            .collect();
        let mut chosen: Vec<_> = here.iter().filter(|(_, at)| at == since).collect();
        if chosen.is_empty() && by_older {
            // Older versions archived the agents first, each at its own time.
            let time = |text: &str| text.parse::<jiff::Timestamp>().ok();
            let shortly_before = |at: &str| {
                let away = time(since).zip(time(at));
                away.is_some_and(|(since, at)| {
                    (0..=60_000).contains(&since.duration_since(at).as_millis())
                })
            };
            chosen = here.iter().filter(|(_, at)| shortly_before(at)).collect();
        }
        let back = chosen.into_iter().map(|(id, _)| self.unarchive(id));
        for error in join_all(back).await.into_iter().filter_map(Result::err) {
            tracing::warn!(%error, workspace, "an agent did not come back with its workspace");
        }
    }

    /// Opens an agent's conversation anew.
    pub async fn refresh(&self, id: &str) -> Result<Refreshed, AgentError> {
        self.find(id).await?.refresh().await
    }

    /// Deletes an agent and all that it said. An agent that is not there is no error.
    pub async fn delete(&self, id: &str) -> Result<(), AgentError> {
        let Some(live) = self.live.read().await.get(id).cloned() else {
            return Ok(());
        };
        let mut departure = live.state.lock().await.leaves(End::Deleted, None);
        live.close().await;
        let agent = {
            let state = live.state.lock().await;
            departure.missed = state.waiting();
            state.agent.clone()
        };
        let (storage, gone) = (Arc::clone(&self.storage), id.to_owned());
        // The record goes last, so that after an error the agent is still there to try again.
        let deleted = in_background(move || {
            let conversation = storage.conversations.delete(&gone);
            conversation.map_err(std::io::Error::other)?;
            let waiting = storage.waiting.clear(&gone);
            waiting.map_err(std::io::Error::other)?;
            storage.records.delete(&gone)
        });
        if let Err(error) = deleted.await {
            let again = self.watch(agent, None);
            self.live.write().await.insert(id.into(), again);
            self.updates.publish(Update::Stays(id.into()));
            return Err(error.into());
        }
        let known = self.live.write().await.remove(id).is_some();
        if known {
            self.updates.publish(Update::Left(Box::new(departure)));
        }
        if known && agent.visibility != Visibility::Internal {
            self.updates.publish(Update::Removed {
                agent: agent.id.clone(),
                workspace: agent.workspace_id.clone(),
            });
        }
        Ok(())
    }
}

/// Returns the agent that this one worked for.
async fn detach(live: &Live) -> Option<String> {
    let mut state = live.state.lock().await;
    let agent = &mut state.agent;
    let parent = agent.parent().map(str::to_owned);
    if agent.detach() {
        agent.updated_at = now_after(&agent.updated_at);
        state.publish_agent();
    }
    parent
}
