//! The helpers that an agent's provider started by itself.

use std::collections::{BTreeMap, HashMap};

use paseo_core::agents::subagents::{
    Archived, Change, Description, Selection, Status, Subagent, archive, listed,
};
use paseo_core::agents::{Agent, Visibility};
use paseo_core::timeline::Part;
use uuid::Uuid;

use super::live::State;
use super::{AgentError, Agents, Page, now};
use crate::adapters::storage::{Conversation, Storage};
use crate::updates::{SubagentNews, SubagentUpdate, Update};

/// What an open conversation knows about its helpers.
#[derive(Default)]
pub struct Subagents {
    /// Those that this conversation started and that still work, with the time of their last
    /// change.
    working: BTreeMap<String, String>,
    /// What they said so far. Read again from the disk if a helper speaks after its end.
    histories: HashMap<String, Conversation>,
}

impl Subagents {
    /// Whether one of them still works.
    pub fn work(&self) -> bool {
        !self.working.is_empty()
    }
}

/// A part of what a helper said, and the helper at that moment.
pub struct SubagentReading {
    pub about: Subagent,
    pub page: Page,
}

impl State {
    /// Takes over what the provider tells about a helper, saves it and tells clients.
    pub fn note_subagent(&mut self, change: Change) {
        let id = change.id().to_owned();
        if let Err(error) = self.take_subagent(change) {
            tracing::error!(%error, agent = self.agent.id, id, "news of a helper was lost");
        }
    }

    fn take_subagent(&mut self, change: Change) -> Result<(), AgentError> {
        let id = change.id().to_owned();
        let Agent {
            id: agent,
            provider,
            ..
        } = &*self.agent;
        let store = &self.storage.subagents;
        let news = match change {
            Change::Described(description) => {
                let starts = description.status == Some(Status::Running);
                let epoch = Uuid::new_v4().to_string();
                let change = |known| description.onto(known, agent, provider, &now());
                let Some(about) = store.describe(agent, &id, &epoch, change)? else {
                    return Ok(());
                };
                if about.status == Status::Running {
                    if starts || self.subagents.working.contains_key(&id) {
                        let at = about.updated_at.clone();
                        self.subagents.working.insert(id.clone(), at);
                    }
                } else {
                    self.subagents.working.remove(&id);
                    self.subagents.histories.remove(&id);
                }
                SubagentNews::Described(Box::new(about))
            }
            Change::Item { item, at, .. } => {
                let mut history = match self.subagents.histories.remove(&id) {
                    Some(history) => history,
                    None => store
                        .load(agent, &id, provider)?
                        .unwrap_or_else(|| store.begin(provider, Uuid::new_v4().to_string())),
                };
                let at = at.unwrap_or_else(now);
                let item = item.limited();
                let seq = history.next_seq();
                let rows = vec![(item.clone(), at.clone())];
                if !store.add(agent, &id, &mut history, provider, rows)? {
                    return Ok(());
                }
                let epoch = history.epoch.clone();
                if self.subagents.working.contains_key(&id) {
                    self.subagents.histories.insert(id.clone(), history);
                }
                let provider = provider.clone();
                SubagentNews::Row {
                    provider,
                    item,
                    at,
                    seq,
                    epoch,
                }
            }
            Change::Removed { .. } => {
                if !store.remove(agent, &id)? {
                    return Ok(());
                }
                self.drop_subagent(id);
                return Ok(());
            }
        };
        self.publish_subagent(id, news);
        Ok(())
    }

    /// Forgets a helper that is gone from the disk, and tells clients.
    pub fn drop_subagent(&mut self, id: String) {
        self.subagents.working.remove(&id);
        self.subagents.histories.remove(&id);
        self.publish_subagent(id, SubagentNews::Removed);
    }

    /// The provider's conversation closed, and its helpers with it. The others keep what was last
    /// said about them, because nobody saw how they ended.
    pub fn stop_subagents(&mut self) {
        let working = std::mem::take(&mut self.subagents).working;
        for id in working.into_keys() {
            self.note_subagent(Change::Described(Box::new(Description {
                id,
                status: Some(Status::Canceled),
                ..Description::default()
            })));
        }
    }

    pub(super) fn publish_subagent(&mut self, id: String, news: SubagentNews) {
        self.agent.subagents_work_since = self.subagents.working.values().max().cloned();
        if self.agent.visibility == Visibility::Internal {
            return;
        }
        self.updates
            .publish(Update::Subagent(Box::new(SubagentUpdate {
                agent: self.agent.id.clone(),
                workspace: self.agent.workspace_id.clone(),
                id,
                news,
            })));
    }
}

/// Saves the helpers of an earlier conversation. The ones that are there already stay as they are.
/// `provider` is the one to name for them. Returns what changed.
pub fn keep_subagents(
    storage: &Storage,
    agent: &Agent,
    provider: &str,
    past: Vec<Change>,
) -> rusqlite::Result<Vec<(String, SubagentNews)>> {
    let store = &storage.subagents;
    let mut all = vec![];
    let known = store.children(&agent.id)?;
    let mut histories: HashMap<String, Conversation> = HashMap::new();
    for change in past {
        let id = change.id().to_owned();
        if known.iter().any(|child| child.id == id) {
            continue;
        }
        let mut epoch = || {
            let new = || store.begin(provider, Uuid::new_v4().to_string());
            histories
                .entry(id.clone())
                .or_insert_with(new)
                .epoch
                .clone()
        };
        match change {
            Change::Described(description) => {
                let change = |known| description.onto(known, &agent.id, provider, &now());
                if let Some(about) = store.describe(&agent.id, &id, &epoch(), change)? {
                    all.push((id, SubagentNews::Described(Box::new(about))));
                }
            }
            Change::Item { item, at, .. } => {
                let (epoch, at) = (epoch(), at.unwrap_or_else(now));
                let Some(history) = histories.get_mut(&id) else {
                    continue;
                };
                let (item, seq) = (item.limited(), history.next_seq());
                let rows = vec![(item.clone(), at.clone())];
                if store.add(&agent.id, &id, history, provider, rows)? {
                    let provider = provider.into();
                    let news = SubagentNews::Row {
                        provider,
                        item,
                        at,
                        seq,
                        epoch,
                    };
                    all.push((id, news));
                }
            }
            Change::Removed { .. } => {
                histories.remove(&id);
                if store.remove(&agent.id, &id)? {
                    all.push((id, SubagentNews::Removed));
                }
            }
        }
    }
    Ok(all)
}

impl Agents {
    /// The helpers of an agent, the oldest first.
    pub async fn subagents(
        &self,
        id: &str,
        archived_too: bool,
    ) -> Result<Vec<Subagent>, AgentError> {
        let live = self.find_public(id).await?;
        // Read with the lock held, so that no helper changes meanwhile.
        let _state = live.state.lock().await;
        Ok(listed(self.storage.subagents.children(id)?, archived_too))
    }

    /// Puts away the helpers of an agent that are done.
    pub async fn archive_subagents(
        &self,
        id: &str,
        selection: &Selection,
    ) -> Result<Archived, AgentError> {
        let live = self.find_public(id).await?;
        let mut state = live.state.lock().await;
        let archived = self.storage.subagents.change_all(id, |children| {
            let archived = archive(children, selection, &now());
            (archived.changed.clone(), archived)
        })?;
        for about in &archived.changed {
            let news = SubagentNews::Described(Box::new(about.clone()));
            state.publish_subagent(about.id.clone(), news);
        }
        Ok(archived)
    }

    /// What a helper said. `epoch` is the numbering that the reader's place belongs to.
    pub async fn read_subagent(
        &self,
        id: &str,
        helper: &str,
        part: Part,
        epoch: Option<&str>,
        limit: usize,
    ) -> Result<SubagentReading, AgentError> {
        let live = self.find_public(id).await?;
        let state = live.state.lock().await;
        let children = self.storage.subagents.children(id)?;
        let mut children = listed(children, true).into_iter();
        let about = children.find(|about| about.id == helper);
        let about = about.ok_or(AgentError::NoSubagent)?;
        let read;
        let history = match state.subagents.histories.get(helper) {
            Some(history) => history,
            None => {
                let found = self.storage.subagents.load(id, helper, &about.provider)?;
                read = found.ok_or(AgentError::NoSubagent)?;
                &read
            }
        };
        let page = Page::of(history, part, epoch, limit, false, true)?;
        Ok(SubagentReading { about, page })
    }
}
