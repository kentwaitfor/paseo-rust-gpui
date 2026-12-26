//! Going back to an earlier message, in the conversation, the files, or both.
//!
//! The intent is saved before the provider is asked, and its answer before ours changes. So the
//! daemon can stop at any point, and the next use of the agent finishes the work or finds out what
//! the provider did.

use std::sync::Arc;

use paseo_core::agents::subagents::started_by;
use paseo_core::agents::{Capabilities, Status};
use paseo_core::timeline::{Cut, Intent, Item, Verdict};
use thiserror::Error;
use uuid::Uuid;

use super::{Live, Opens};
use crate::agents::AgentError;
use crate::providers::{Extent, Handle, Rewound};
use crate::updates::{Retired, Update};

#[derive(Debug, Clone, Error)]
pub enum RewindError {
    #[error("Cannot rewind before the provider acknowledges the submitted prompt")]
    NotNamed,
    #[error("The message to rewind to is no longer in the conversation")]
    Gone,
    #[error("Provider does not support rewinding {}", .0.name())]
    Unsupported(Extent),
    #[error("The provider's rewind boundary does not match this conversation")]
    OtherConversation,
    #[error(
        "Paseo could not confirm whether the conversation was rewound. Reload the agent to check, \
         or fork the chat from an earlier message."
    )]
    Unsure,
    #[error("The provider finished the rewind, but its history still contains the message")]
    NothingHappened,
}

/// What became of a rewind that was still open.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Settled {
    /// There was none.
    None,
    Done,
    /// The provider never did it.
    Dropped,
    /// Nobody knows.
    Open,
}

impl Live {
    /// Goes back to before a message. A running turn stops for it. `by` is the client that asked.
    pub async fn rewind(
        self: &Arc<Self>,
        message: &str,
        extent: Extent,
        by: Option<Uuid>,
    ) -> Result<(), AgentError> {
        let _lane = self.lane.lock().await;
        {
            // Like Paseo, which only rewinds an agent that something else has opened. One whose
            // provider ended by itself is still open.
            let agent = &self.state.lock().await.agent;
            if agent.status() == Status::Closed {
                return Err(AgentError::UnknownAgent(agent.id.clone()));
            }
        }
        let handle = self.open().await?;
        if extent != Extent::Files {
            self.settle_rewind(by).await?;
        }
        let (name, intent) = self.target(message, extent).await?;
        let stopped = self.stop_for_rewind().await;
        let asked = match stopped {
            Ok(()) => self.ask_to_rewind(&*handle, &name, extent).await,
            Err(error) => Err(error),
        };
        let Rewound { cut, saved } = match asked {
            Ok(rewound) => rewound,
            Err(error) => {
                if intent.is_some() {
                    self.keep_intent(None).await?;
                }
                return Err(error);
            }
        };
        if let Some(saved) = saved {
            let mut state = self.state.lock().await;
            state.agent.saved_as(saved);
            state.publish_agent();
        }
        // The agent has to know the provider's new conversation before the old one is given up.
        self.saved().await?;
        let Some(mut intent) = intent else {
            return Ok(());
        };
        if let Some(cut) = cut {
            intent.cut = Some(cut);
            self.keep_intent(Some(&intent)).await?;
            return self.finish_rewind(&intent, by).await;
        }
        // Only the conversation itself can tell now, when it is opened again.
        self.shut().await;
        let handle = self.connect_again(Opens::Again).await?;
        match self.judge_rewind(&*handle, by).await? {
            Settled::Done => Ok(()),
            Settled::Dropped => Err(RewindError::NothingHappened.into()),
            Settled::None | Settled::Open => Err(RewindError::Unsure.into()),
        }
    }

    /// The provider's name for the message, and the intent, which is saved. Files alone need none.
    async fn target(
        &self,
        message: &str,
        extent: Extent,
    ) -> Result<(String, Option<Intent>), AgentError> {
        let mut state = self.state.lock().await;
        let entry = state.history()?.message(message)?;
        let name = match entry
            .as_ref()
            .map(|entry| (&entry.item, &entry.provider_message_id))
        {
            Some((_, Some(name))) => name.clone(),
            Some((
                Item::UserMessage {
                    client_message_id: Some(own),
                    ..
                },
                None,
            )) if own == message => return Err(RewindError::NotNamed.into()),
            _ => message.to_owned(),
        };
        if extent == Extent::Files {
            return Ok((name, None));
        }
        let intent = Intent {
            id: Uuid::new_v4().to_string(),
            message_id: message.into(),
            target_seq: entry.ok_or(RewindError::Gone)?.seq_start,
            cut: None,
        };
        let conversations = &self.storage.conversations;
        conversations.set_rewind(&state.agent.id, Some(&intent))?;
        Ok((name, Some(intent)))
    }

    /// Unlike a stop by the user, this lets the messages that wait go on, once the rewind is over.
    async fn stop_for_rewind(&self) -> Result<(), AgentError> {
        let turn = self
            .state
            .lock()
            .await
            .agent
            .turn()
            .map(|turn| turn.id.clone());
        match turn {
            Some(turn) => self.stop(&turn, "rewind").await,
            None => Ok(()),
        }
    }

    /// After an error the provider's conversation is as before.
    async fn ask_to_rewind(
        &self,
        handle: &dyn Handle,
        message: &str,
        extent: Extent,
    ) -> Result<Rewound, AgentError> {
        let can = self.state.lock().await.agent.session.capabilities;
        if !extent.is_possible(can) {
            return Err(RewindError::Unsupported(extent).into());
        }
        Ok(handle.rewind(message, extent).await?)
    }

    async fn keep_intent(&self, intent: Option<&Intent>) -> Result<(), AgentError> {
        let state = self.state.lock().await;
        let conversations = &self.storage.conversations;
        Ok(conversations.set_rewind(&state.agent.id, intent)?)
    }

    pub(super) async fn open_intent(&self) -> Result<Option<Intent>, AgentError> {
        let state = self.state.lock().await;
        Ok(self.storage.conversations.rewind(&state.agent.id)?)
    }

    /// Finishes a rewind that the provider did, before the conversation goes on. It is an error if
    /// nobody knows whether it did.
    pub(super) async fn settle_rewind(&self, by: Option<Uuid>) -> Result<(), AgentError> {
        match self.open_intent().await? {
            None => Ok(()),
            Some(intent) if intent.cut.is_some() => self.finish_rewind(&intent, by).await,
            Some(_) => Err(RewindError::Unsure.into()),
        }
    }

    /// Finds out what became of an open rewind, now that the provider opened its conversation
    /// again.
    pub(super) async fn judge_open_rewind(&self, handle: &dyn Handle) {
        if let Err(error) = self.judge_rewind(handle, None).await {
            tracing::warn!(%error, "a rewind stays open");
        }
    }

    async fn judge_rewind(
        &self,
        handle: &dyn Handle,
        by: Option<Uuid>,
    ) -> Result<Settled, AgentError> {
        let Some(mut intent) = self.open_intent().await? else {
            return Ok(Settled::None);
        };
        if intent.cut.is_none() {
            let messages = handle.messages().await?;
            let verdict = self
                .state
                .lock()
                .await
                .history()?
                .judge(&intent, &messages)?;
            match verdict {
                Verdict::Unknown => return Ok(Settled::Open),
                Verdict::Unchanged => {
                    self.keep_intent(None).await?;
                    return Ok(Settled::Dropped);
                }
                Verdict::Applied(cut) => intent.cut = Some(cut),
            }
            self.keep_intent(Some(&intent)).await?;
        }
        self.finish_rewind(&intent, by).await?;
        Ok(Settled::Done)
    }

    /// Our conversation follows the provider's.
    async fn finish_rewind(&self, intent: &Intent, by: Option<Uuid>) -> Result<(), AgentError> {
        let cut = intent.cut.as_ref().unwrap_or(&Cut::AtTarget);
        let mut state = self.state.lock().await;
        state.flush();
        let agent = state.agent.id.clone();
        let history = state.history()?;
        let from = history.cut_from(intent.target_seq, cut)?;
        let from = from.ok_or(RewindError::OtherConversation)?;
        let (retirement, left) = history.retire(from)?;
        let (epoch, count) = (history.epoch.clone(), history.retirements());
        let kept = self
            .storage
            .subagents
            .children(&agent)
            .and_then(|children| {
                let helpers = started_by(&left, children);
                let conversations = &self.storage.conversations;
                conversations.retire(&agent, retirement, &left, &helpers)?;
                Ok(helpers)
            });
        let helpers = kept.inspect_err(|_| {
            // It is read again, as it is on the disk.
            state.history = None;
        })?;
        for helper in helpers {
            state.drop_subagent(helper);
        }
        state.publish_agent();
        state.updates.publish(Update::Retired(Retired {
            agent,
            epoch,
            count,
            retirement,
            by,
        }));
        Ok(())
    }
}

impl Extent {
    pub fn name(self) -> &'static str {
        match self {
            Self::Conversation => "conversation",
            Self::Files => "files",
            Self::Both => "both",
        }
    }

    fn is_possible(self, can: Capabilities) -> bool {
        match self {
            Self::Conversation => can.rewind_conversation,
            Self::Files => can.rewind_files,
            Self::Both => can.rewind_both,
        }
    }
}

#[cfg(test)]
mod tests;
