//! Moving an agent to another provider, with a message for it.
//!
//! The new conversation opens while the old one is still there, so a provider that does not start
//! leaves the agent as it was. From the row that tells of the move on, the agent belongs to the new
//! provider. If the daemon stops right after it, the next start finishes the move.

use std::sync::Arc;

use paseo_core::agents::mailbox::Haste;
use paseo_core::agents::{Block, Change, Config, Former, Prompt, Saved, Session, Target};
use paseo_core::timeline::{Handover, Item, hand_over};
use serde_json::{Map, Value, json};
use thiserror::Error;
use uuid::Uuid;

use super::{Given, Live, Place, State};
use crate::adapters::storage::{Conversation, Moving};
use crate::agents::{AgentError, Message, Queued, When, check_enabled, now, prepare};
use crate::catalogs::Offered;
use crate::providers::{Opened, Opening, Provider};
use crate::updates::News;

#[derive(Debug, Clone, Error)]
pub enum SwitchError {
    #[error("Agent is archived: {0}")]
    Archived(String),
    #[error("Cannot switch provider while agent {0} is running")]
    Running(String),
    #[error("Cannot switch provider while agent {0} has pending permission requests")]
    Asks(String),
    #[error("Agent {agent} is already using provider '{provider}'")]
    SameProvider { agent: String, provider: String },
    #[error("Unknown provider '{provider}'. Configured providers: {known}.")]
    NoProvider { provider: String, known: String },
    #[error(
        "Cannot update settings while agent {0} is switching providers without specifying \
         expectedProvider"
    )]
    Unfinished(String),
    #[error("Cannot rewind to a message from a previous provider segment")]
    EarlierProvider,
    /// The agent moved, but its first turn there did not begin.
    #[error("{0}")]
    NotStarted(Box<AgentError>),
}

impl Live {
    /// Takes a message of the user for another provider.
    pub(super) async fn send_elsewhere(
        self: &Arc<Self>,
        message: Message,
        target: Target,
        when: When,
    ) -> Result<Option<Queued>, AgentError> {
        let text = message.content.text.clone();
        if when == When::Next {
            self.name_after(&text).await;
            return self.queue(message, None, Place::Last).await;
        }
        // Messages that wait already were meant for the provider that the agent has now.
        let first = (Some(Haste::Replace), Place::BeforeMoves);
        if self.waits_for_this_provider().await {
            return self.queue(message, first.0, first.1).await;
        }
        let order = self.order.lock().await;
        if self.waits_for_this_provider().await {
            drop(order);
            return self.queue(message, first.0, first.1).await;
        }
        let (stops, unnamed) = {
            let state = self.state.lock().await;
            if let Some(known) = state.accepted_before(&message)? {
                return Ok(known);
            }
            (state.stops, state.agent.last_user_message_at.is_none())
        };
        let goes_on = (!super::Mail::is_command(&message)).then_some(stops);
        let switched = self.switch(&message, &target, false, goes_on).await;
        let stays = match &switched {
            Err(AgentError::Switch(SwitchError::NotStarted(_))) | Ok(()) => false,
            Err(_) => true,
        };
        if unnamed && !stays {
            let mut state = self.state.lock().await;
            if state.agent.title.is_none() {
                state.agent.title = paseo_core::agents::title_from(&text);
                state.publish_agent();
            }
        }
        switched.map(|()| None)
    }

    async fn waits_for_this_provider(&self) -> bool {
        self.state.lock().await.queue.waits_before_move()
    }

    /// Delivers a message from the queue that moves the agent. `stops_turn` if it does not wait for
    /// the end of the running turn. Only called with the order held.
    pub(super) async fn deliver_elsewhere(
        self: &Arc<Self>,
        message: &Message,
        target: &Target,
        stops_turn: bool,
    ) -> Given {
        match self.switch(message, target, stops_turn, None).await {
            Ok(()) => Given::Taken,
            Err(AgentError::Switch(SwitchError::SameProvider { .. })) => {
                self.deliver_with_choices(message, target).await
            }
            Err(AgentError::Switch(SwitchError::Running(_))) if !stops_turn => Given::Refused,
            Err(error) => Given::Failed(error),
        }
    }

    /// The agent has the provider already, so it only takes the user's other choices.
    async fn deliver_with_choices(self: &Arc<Self>, message: &Message, target: &Target) -> Given {
        let _lane = self.lane.lock().await;
        let some = |choice: &Option<String>| choice.clone().filter(|choice| !choice.is_empty());
        let options = target.options.clone().filter(|options| !options.is_empty());
        let changes = [
            some(&target.model).map(|model| Change::Model(Some(model))),
            some(&target.mode).map(Change::Mode),
            some(&target.thinking).map(|level| Change::Thinking(Some(level))),
            options.map(Change::Options),
        ];
        for change in changes.into_iter().flatten() {
            if let Err(error) = self.change_now(change).await {
                self.state.lock().await.expect_no_turn();
                return Given::Failed(error);
            }
        }
        self.begin_waiting(std::slice::from_ref(message)).await
    }

    /// Moves the agent and starts its first turn there. After an error other than
    /// [`SwitchError::NotStarted`] it is where it was. Only called with the order held.
    async fn switch(
        self: &Arc<Self>,
        message: &Message,
        target: &Target,
        stops_turn: bool,
        goes_on: Option<u64>,
    ) -> Result<(), AgentError> {
        self.state.lock().await.moving = true;
        let switched = match self.move_to(message, target, stops_turn).await {
            Ok(_lane) => {
                let started = self.start(std::slice::from_ref(message), goes_on).await;
                started.map_err(|error| SwitchError::NotStarted(Box::new(error)).into())
            }
            // The message may still go to the provider that the agent has.
            Err(error @ AgentError::Switch(SwitchError::SameProvider { .. })) => Err(error),
            Err(error) => {
                self.state.lock().await.expect_no_turn();
                Err(error)
            }
        };
        self.state.lock().await.moving = false;
        self.changed.send_replace(());
        switched
    }

    /// Returns the lane, so that nothing comes before the first turn.
    async fn move_to(
        self: &Arc<Self>,
        message: &Message,
        target: &Target,
        stops_turn: bool,
    ) -> Result<tokio::sync::MutexGuard<'_, ()>, AgentError> {
        let lane = self.lane.lock().await;
        let running = self
            .state
            .lock()
            .await
            .agent
            .turn()
            .map(|turn| turn.id.clone());
        if let Some(turn) = running.filter(|_| stops_turn) {
            self.target_provider(&target.provider).await?;
            self.make_room(&turn, "switch").await?;
        }
        let agent = {
            let mut state = self.state.lock().await;
            state.check_can_move()?;
            if state.agent.provider == target.provider {
                if state.history()?.is_segment_empty() {
                    // The first turn there did not begin the last time.
                    return Ok(lane);
                }
                let (agent, provider) = (state.agent.id.clone(), target.provider.clone());
                return Err(SwitchError::SameProvider { agent, provider }.into());
            }
            super::Agent::from(state.agent.clone())
        };
        let provider = self.target_provider(&target.provider).await?;
        let mut config = agent.config_for(target);
        let (id, cwd) = (&target.provider, &agent.cwd);
        prepare(&self.catalogs, id, &*provider, cwd, &mut config, true).await?;
        // The user can still go back to an earlier message meanwhile.
        drop(lane);
        let opening = Opening {
            agent: agent.id,
            workspace: agent.workspace_id,
            cwd: agent.cwd,
            config: config.clone(),
            variables: agent.variables,
            title: agent.title,
            resume: None,
            waiting: vec![],
            passing: false,
            ..Opening::default()
        };
        let opened = provider.open(opening).await?;
        let handle = Arc::clone(&opened.handle);
        let lane = self.lane.lock().await;
        let moved = self.move_over(message, target, &*provider, config, opened);
        if let Err(error) = moved.await {
            handle.close().await;
            return Err(error);
        }
        Ok(lane)
    }

    /// The provider to move to, if it can be used.
    async fn target_provider(&self, id: &str) -> Result<Arc<dyn Provider>, AgentError> {
        let Some(provider) = self.catalogs.provider(id) else {
            let known: Vec<_> = self.catalogs.providers().keys().cloned().collect();
            return Err(SwitchError::NoProvider {
                provider: id.into(),
                known: known.join(", "),
            }
            .into());
        };
        check_enabled(id, &*provider)?;
        let cwd = self.state.lock().await.agent.cwd.clone();
        let entry = self.catalogs.one(&Some(cwd), id).await;
        if entry.is_some_and(|entry| matches!(entry.offered, Offered::Missing)) {
            return Err(AgentError::Unavailable(id.into()));
        }
        Ok(provider)
    }

    /// Gives up the old conversation for the new one. Only called with the lane held.
    async fn move_over(
        self: &Arc<Self>,
        message: &Message,
        target: &Target,
        provider: &dyn Provider,
        config: Config,
        opened: Opened,
    ) -> Result<(), AgentError> {
        self.state.lock().await.check_can_move()?;
        self.settle_rewind(None).await?;
        let Opened {
            session,
            events,
            handle,
        } = opened;
        let mut moving = self.intent(message, target, &config, &session).await?;
        let agent = self.state.lock().await.agent.id.clone();
        let conversations = &self.storage.conversations;
        conversations.set_moving(&agent, Some(&moving))?;
        self.shut_quietly().await;
        let moved = self
            .state
            .lock()
            .await
            .move_over(&mut moving, provider, session);
        if let Err(error) = moved {
            self.state.lock().await.publish_agent();
            if let Err(error) = conversations.set_moving(&agent, None) {
                tracing::warn!(%error, "a move that did not happen is still noted");
            }
            return Err(error);
        }
        self.connect(handle, events);
        // The move is only over when the agent on the disk has the new provider, too.
        let settled = match self.saved().await {
            Ok(()) => conversations.set_moving(&agent, None).map_err(Into::into),
            Err(error) => Err(error),
        };
        if let Err(error) = settled {
            tracing::error!(%error, agent, "a move is finished with the next start");
        }
        Ok(())
    }

    async fn intent(
        &self,
        message: &Message,
        target: &Target,
        config: &Config,
        session: &Session,
    ) -> Result<Moving, AgentError> {
        let mut state = self.state.lock().await;
        state.flush();
        let Handover { summary, .. } = state.handover(&target.provider)?;
        let to = (!session.id.is_empty()).then(|| Former {
            provider: target.provider.clone(),
            saved: Saved {
                id: session.id.clone(),
                native_handle: session.native_handle.clone(),
                metadata: session.metadata.clone(),
            },
        });
        Ok(Moving {
            id: Uuid::new_v4().to_string(),
            message: message.id.clone(),
            from_provider: state.agent.provider.clone(),
            from: state.agent.conversation(),
            from_model: state.agent.model().map(str::to_owned),
            to_provider: target.provider.clone(),
            config: config.clone(),
            to,
            context: summary,
            marker: None,
        })
    }

    /// Puts the conversations with earlier providers away with the agent, or brings them back. The
    /// agent does not need them, so an error changes nothing.
    pub(super) async fn put_former_away(&self, away: bool) {
        let former = self.state.lock().await.agent.former.clone();
        for Former { provider, saved } in former {
            let Some(known) = self.catalogs.provider(&provider) else {
                continue;
            };
            let session = Session {
                id: saved.id,
                native_handle: saved.native_handle,
                metadata: saved.metadata,
                ..Session::default()
            };
            if let Err(error) = known.put_away(&session, away).await {
                tracing::warn!(%error, provider, away, "an earlier conversation stays as it is");
            }
        }
    }
}

impl State {
    fn check_can_move(&self) -> Result<(), SwitchError> {
        let agent = &self.agent;
        if agent.archived_at.is_some() {
            return Err(SwitchError::Archived(agent.id.clone()));
        }
        if agent.turn().is_some() {
            return Err(SwitchError::Running(agent.id.clone()));
        }
        if !agent.requests().is_empty() {
            return Err(SwitchError::Asks(agent.id.clone()));
        }
        Ok(())
    }

    fn handover(&mut self, to: &str) -> Result<Handover, AgentError> {
        let title = self.agent.title.clone();
        let tell = |agent: &super::Agent, history: &Conversation| {
            hand_over(history, &agent.provider, to, title.as_deref(), &agent.cwd)
        };
        self.look(tell)
    }

    /// Puts the conversation before a message if the provider has heard nothing of it yet.
    pub(super) fn introduce(&mut self, prompt: &mut Prompt) -> Result<(), AgentError> {
        let is_chat = |block: &Block| matches!(block, Block::Attached(one) if one["contextKind"] == "chat_history");
        if !self.history()?.is_new_to_provider()? || prompt.blocks.iter().any(is_chat) {
            return Ok(());
        }
        let provider = self.agent.provider.clone();
        if let Some(told) = self.handover(&provider)?.attached() {
            prompt.blocks.insert(0, Block::Attached(told));
        }
        Ok(())
    }

    /// The provider did not take the messages of a turn, so it still does not know them.
    pub(super) fn reject(&mut self, turn: &str) {
        let (agent, storage) = (self.agent.id.clone(), Arc::clone(&self.storage));
        let Ok(history) = self.history() else { return };
        let rejected = history.reject(turn).unwrap_or_else(|error| {
            tracing::error!(%error, agent, "refused messages were not noted");
            vec![]
        });
        for entry in rejected {
            if let Err(error) = super::save_change(&storage, &agent, history, [entry]) {
                tracing::error!(%error, agent, "a refused message was not noted");
            }
        }
    }

    /// Adds the row that tells of the move, from which on it counts, and changes the agent.
    fn move_over(
        &mut self,
        moving: &mut Moving,
        provider: &dyn Provider,
        session: Session,
    ) -> Result<(), AgentError> {
        if self.saves.is_none() {
            return Err(AgentError::Closing);
        }
        let at = now();
        let mut agent = self.agent.clone();
        let config = moving.config.clone();
        agent.move_over(moving.to_provider.clone(), config, session, &at);
        agent.options = provider.options(std::mem::take(&mut agent.options));
        let item = marker(moving, agent.model());

        let storage = Arc::clone(&self.storage);
        let history = self.history()?;
        let added = history.append(&moving.to_provider, item.clone(), None, &at)?;
        moving.marker = Some(added.seq);
        let saved = storage
            .conversations
            .move_over(&agent.id, &added, &item, moving);
        let seq = added.seq;
        history.shelved(seq, saved.is_ok());
        let epoch = history.epoch.clone();
        let retirements = history.retirements();
        if let Err(error) = saved {
            // It is read again, as it is on the disk.
            self.history = None;
            return Err(error.into());
        }
        self.agent = agent;
        let news = News::Row {
            item,
            seq,
            epoch,
            retirements,
        };
        self.publish_news(None, at, news);
        self.publish_agent();
        self.agent.ready(&now());
        self.publish_agent();
        self.tell_of_opening(provider);
        Ok(())
    }
}

/// The row that tells of a move.
fn marker(moving: &Moving, model: Option<&str>) -> Item {
    let name = |former: &Option<Former>| former.as_ref().map(|former| former.saved.id.clone());
    let fields = [
        ("type", json!("provider_switch")),
        ("fromProvider", json!(moving.from_provider)),
        ("toProvider", json!(moving.to_provider)),
        ("fromModel", json!(moving.from_model)),
        ("toModel", json!(model)),
        ("fromSessionId", json!(name(&moving.from))),
        ("toSessionId", json!(name(&moving.to))),
        ("context", json!(moving.context)),
    ];
    let fields = fields.map(|(name, value)| (name.to_owned(), value));
    Item::Other(fields.into_iter().collect::<Map<String, Value>>())
}
