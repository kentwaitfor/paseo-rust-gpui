//! News about conversations, for clients that follow them.

use std::collections::HashSet;

use paseo_core::agents::Going;
use paseo_core::timeline::epoch_for;
use paseo_protocol::{
    AgentBackgroundWorkUpdateMessage, AgentBackgroundWorkUpdateMessagePayload,
    AgentTimelineReplacementMessage, AgentTimelineReplacementMessagePayload,
    AgentTimelineRewindMessage, AgentTimelineRewindMessagePayload, DaemonFrame,
    SessionEventSubscription as Event, SessionOutboundMessage,
};

use super::Outbox;
use crate::connections::server_info::session;
use crate::connections::{Daemon, describe_agent, subagent_requests};
use crate::updates::{News, Retired, Stream, SubagentNews, SubagentUpdate};

pub struct WantedQueue {
    pub(super) subscription: String,
    pub(super) agent: String,
    /// The number of the last change that the client heard about.
    told: u64,
}

impl Outbox {
    pub fn follow_timelines(&self, subscription: String, agents: HashSet<String>) {
        let mut wanted = self.wanted();
        self.make_room(&mut wanted.timelines);
        wanted.timelines.push((subscription, agents));
        drop(wanted);
        self.looks_elsewhere();
    }

    pub fn follow_queue(&self, subscription: String, agent: String, told: u64) {
        self.wanted().queues.push(WantedQueue {
            subscription,
            agent,
            told,
        });
    }

    /// A client that does not know this hears that the numbering is a new one, or gets the whole
    /// conversation again.
    pub(super) async fn retired(&self, retired: &Retired, daemon: &Daemon) -> Vec<DaemonFrame> {
        let agent_id = &retired.agent;
        let is_old = self.form.old.is_some();
        let epoch = epoch_for(&retired.epoch, retired.count, self.form.rewinds);
        let followers: Vec<_> = {
            let wanted = self.wanted();
            let timelines = wanted.timelines.iter();
            let followers = timelines.filter(|(_, ids)| ids.contains(agent_id));
            followers.map(|(id, _)| Some(id.clone())).collect()
        };
        if self.form.rewinds {
            let number = |seq| i64::try_from(seq).unwrap_or(i64::MAX);
            let rewind = |subscription_id| {
                let payload = AgentTimelineRewindMessagePayload {
                    subscription_id,
                    agent_id: agent_id.clone(),
                    epoch: epoch.clone(),
                    seq: number(retired.retirement.seq),
                    retire_from_seq: number(retired.retirement.retire_from_seq),
                };
                session(SessionOutboundMessage::AgentTimelineRewind(Box::new(
                    AgentTimelineRewindMessage {
                        r#type: Default::default(),
                        payload,
                    },
                )))
            };
            return followers.into_iter().map(rewind).collect();
        }
        // An old client that went back itself reads the conversation again by itself.
        let hears = self.form.replacements && retired.by != Some(self.id);
        if !is_old || self.form.replacements {
            let replacement = |subscription_id| {
                let payload = AgentTimelineReplacementMessagePayload {
                    subscription_id,
                    agent_id: agent_id.clone(),
                    epoch: epoch.clone(),
                };
                session(SessionOutboundMessage::AgentTimelineReplacement(Box::new(
                    AgentTimelineReplacementMessage {
                        r#type: Default::default(),
                        payload,
                    },
                )))
            };
            let followers = followers.into_iter().filter(|_| !is_old || hears);
            return followers.map(replacement).collect();
        }
        let rows = daemon.agents.look(agent_id, |agent, history| {
            let news = history.entries().iter().map(|entry| Stream {
                agent: agent.id.clone(),
                provider: entry.provider.clone(),
                turn: entry.turn_id.clone(),
                at: entry.timestamp.clone(),
                news: News::Row {
                    item: entry.item.clone(),
                    seq: entry.seq_end,
                    epoch: retired.epoch.clone(),
                    retirements: retired.count,
                },
            });
            news.collect::<Vec<_>>()
        });
        let rows = rows.await.unwrap_or_default().into_iter();
        rows.filter_map(|row| describe_agent::stream(&row, None, false).ok())
            .map(|row| session(SessionOutboundMessage::AgentStream(Box::new(row))))
            .collect()
    }

    pub(super) async fn queue(&self, agent: &str, daemon: &Daemon) -> Vec<DaemonFrame> {
        let followed: Vec<_> = {
            let wanted = self.wanted();
            let queues = wanted.queues.iter().filter(|queue| queue.agent == agent);
            queues
                .map(|queue| (queue.subscription.clone(), queue.told))
                .collect()
        };
        let mut messages = vec![];
        for (subscription, told) in followed {
            let Some(news) = daemon.lists.queue_news(daemon, agent, told).await else {
                continue;
            };
            let (last, message) = daemon.lists.queue_message(news, &subscription);
            let mut wanted = self.wanted();
            let mut queues = wanted.queues.iter_mut();
            if let Some(queue) = queues.find(|queue| queue.subscription == subscription) {
                queue.told = last;
            }
            messages.push(session(message));
        }
        messages
    }

    /// Something new about a helper of an agent.
    pub(super) async fn subagent(
        &self,
        update: &SubagentUpdate,
        daemon: &Daemon,
    ) -> Vec<DaemonFrame> {
        let workspace = update.workspace.as_deref();
        let mut wanted = self.followers(Event::AgentProviderSubagentsUpdate);
        if !self.form.projectless && !wanted.is_empty() {
            let entry = match workspace {
                Some(id) => daemon.workspaces.find(id).await,
                None => None,
            };
            if entry.is_some_and(|entry| entry.project.is_none()) {
                wanted.clear();
            }
        }
        let message = |id| match subagent_requests::update(update, id, self.form.subagents) {
            Ok(message) => message.map(session),
            Err(error) => {
                tracing::error!(%error, agent = update.agent, "a helper does not fit the protocol");
                None
            }
        };
        let mut messages: Vec<_> = wanted.into_iter().filter_map(message).collect();
        // A workspace shows that they work.
        if let Some(workspace) = workspace
            && !matches!(update.news, SubagentNews::Row { .. })
        {
            messages.extend(self.workspace(workspace, daemon).await);
        }
        messages
    }

    /// What news about a conversation means for clients that only wait for certain events.
    pub(super) fn events(&self, news: &Stream) -> Vec<DaemonFrame> {
        let kind = match news.news {
            News::Asked(_) => Event::AgentPermissionRequest,
            News::Answered { .. } => Event::AgentPermissionResolved,
            _ => return vec![],
        };
        let message = |id| match describe_agent::event(news, id) {
            Ok(message) => message.map(session),
            Err(error) => {
                tracing::error!(%error, agent = news.agent, "an event does not fit the protocol");
                None
            }
        };
        self.followers(kind)
            .into_iter()
            .filter_map(message)
            .collect()
    }

    pub(super) fn stream(&self, news: &Stream) -> Vec<DaemonFrame> {
        let events = self.events(news);
        let mut wanted: Vec<_> = {
            let wanted = self.wanted();
            let wanted = wanted.timelines.iter();
            let wanted = wanted.filter(|(_, ids)| ids.contains(&news.agent));
            wanted.map(|(id, _)| Some(id.clone())).collect()
        };
        let unasked = self.form.old.is_some_and(|old| !old.asks_for_conversations);
        if wanted.is_empty() && unasked {
            wanted.push(None);
        }
        let message = |id| match describe_agent::stream(news, id, self.form.rewinds) {
            Ok(message) => Some(session(SessionOutboundMessage::AgentStream(Box::new(
                message,
            )))),
            Err(error) => {
                tracing::error!(%error, agent = news.agent, "news does not fit the protocol");
                None
            }
        };
        wanted
            .into_iter()
            .filter_map(message)
            .chain(events)
            .collect()
    }

    pub(super) fn background(&self, agent: &str, items: &[Going]) -> Vec<DaemonFrame> {
        let message = |subscription_id| {
            let payload = AgentBackgroundWorkUpdateMessagePayload {
                subscription_id,
                agent_id: agent.into(),
                items: describe_agent::background(items),
            };
            let message = AgentBackgroundWorkUpdateMessage {
                r#type: Default::default(),
                payload,
            };
            let message = Box::new(message);
            session(SessionOutboundMessage::AgentBackgroundWorkUpdate(message))
        };
        let followers = self.followers(Event::AgentBackgroundWorkUpdate);
        followers.into_iter().map(message).collect()
    }
}
