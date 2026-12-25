//! Sending prompts, and the queue of those that wait.

use std::collections::BTreeSet;
use std::sync::Arc;

use paseo_client::prompts::{self, Draft, Message, Pictures, When};
use paseo_client::synced::{AgentQueue, Shown, Status};
use paseo_client::upload::File;
use paseo_client::{Ask, Failure};
use paseo_protocol::{
    ActiveTurnBehavior, AgentPermissionResponse, AgentPermissionResponseMessage,
    AgentPermissionResponseMessageType, AgentProviderSwitchRequest,
    AgentProviderSwitchResponseMessagePayloadDeliveryStatus, AgentQueueMissReason,
    AgentQueuePromoteRequestMessage, AgentQueuePromoteRequestMessageType,
    AgentQueueWithdrawRequestMessage, AgentQueueWithdrawRequestMessageType, AgentRewindMode,
    AgentRewindRequestMessage, AgentRewindRequestMessageType, AgentSnapshotPayload,
    AgentTimelineListPromptsRequestMessage, AgentTimelineListPromptsRequestMessageType,
    AgentTimelineListPromptsResponseMessagePayload, AgentTimelineSearchRequestMessage,
    AgentTimelineSearchRequestMessageType, AgentTimelineSearchResponseMessagePayload,
    CancelAgentRequestMessage, CancelAgentRequestMessageType, ClearAgentAttentionMessage,
    ClearAgentAttentionMessageAgentId, ClearAgentAttentionMessageType, ListCommandsRequest,
    ListCommandsRequestType, ListCommandsResponsePayloadCommandsItem,
    ListProviderFeaturesRequestMessageDraftConfig, QueuedAgentMessagePayload,
    QueuedAgentMessagePayloadState, SendAgentMessageRequest,
    SendAgentMessageResponseMessagePayloadDeliveryStatus, UploadedFileAttachment,
    UploadedFileAttachmentRole,
};
use tokio::sync::watch;

use crate::client::{Client, Synced, new_id, wall_time};

/// What became of a prompt that the daemon took.
#[derive(Debug, Clone, PartialEq)]
pub struct Delivered {
    /// It waits for the end of a turn, whatever the user wanted.
    pub waits: bool,
    /// The agent after it went on with another provider.
    pub agent: Option<AgentSnapshotPayload>,
}

/// The daemon did not take a prompt, as far as anybody knows.
#[derive(Debug, Clone, PartialEq, thiserror::Error)]
#[error("{failure}")]
pub struct Undelivered {
    pub failure: Failure,
    /// The agent, if it went on with another provider all the same.
    pub agent: Option<Box<AgentSnapshotPayload>>,
}

impl From<Failure> for Undelivered {
    fn from(failure: Failure) -> Self {
        Self {
            failure,
            agent: None,
        }
    }
}

impl Client {
    /// Sends a prompt that the agent gets now. It shows in the chat at once, and goes from there if
    /// the daemon does not take it. Let this run to its end.
    pub async fn send_prompt(
        &self,
        agent: &str,
        draft: Draft,
        if_working: ActiveTurnBehavior,
    ) -> Result<Delivered, Undelivered> {
        let id = new_id();
        self.show_prompt(agent, &id, draft.clone());
        let sent = self.deliver(agent, &id, draft, When::Now(if_working)).await;
        // One that waits shows in the queue, and comes to the chat later.
        if sent.as_ref().map_or(true, |sent| sent.waits) {
            self.take_back_prompt(agent, &id);
        }
        sent
    }

    /// Sends a prompt that the agent gets after its turn. It shows in the queue at once. An empty
    /// one is not sent.
    pub async fn queue_prompt(&self, agent: &str, mut draft: Draft) -> Result<(), Undelivered> {
        if draft.is_empty() {
            return Ok(());
        }
        draft.text = draft.text.trim().into();
        let id = new_id();
        let queue = AgentQueue {
            agent: agent.into(),
        };
        let early = self.show_early(queue, draft.waiting(&id, wall_time()));
        match self.deliver(agent, &id, draft, When::Later).await {
            Ok(_) => {
                early.agreed();
                Ok(())
            }
            Err(failure) => {
                early.undo();
                Err(failure)
            }
        }
    }

    async fn deliver(
        &self,
        agent: &str,
        id: &str,
        draft: Draft,
        when: When,
    ) -> Result<Delivered, Undelivered> {
        let pictures = self.prepare_pictures(&draft).await?;
        let server = self.status().server;
        match draft.message(agent, id, when, pictures, server.as_deref())? {
            Message::Prompt(message) => {
                use SendAgentMessageResponseMessagePayloadDeliveryStatus::Queued;

                let answer = self.ask(message).await?;
                let said = &answer.payload;
                if !said.accepted {
                    let error = said.error.clone();
                    let error = error.unwrap_or_else(|| "sendAgentMessage rejected".into());
                    return Err(refused::<SendAgentMessageRequest>(error).into());
                }
                Ok(Delivered {
                    waits: said.delivery_status == Some(Queued),
                    agent: None,
                })
            }
            Message::Switch(message) => {
                use AgentProviderSwitchResponseMessagePayloadDeliveryStatus::Queued;

                let answer = self.ask(message).await?;
                let said = &answer.payload;
                let agent = said.agent.clone();
                let waits = said.delivery_status == Some(Queued);
                if let Some(agent) = agent.clone().filter(|_| !waits) {
                    self.accept_agent(agent);
                }
                if !said.accepted {
                    let error = said.error.clone();
                    let error = error.unwrap_or_else(|| "switchAgentProvider rejected".into());
                    return Err(Undelivered {
                        failure: refused::<AgentProviderSwitchRequest>(error),
                        agent: agent.map(Box::new),
                    });
                }
                Ok(Delivered { waits, agent })
            }
        }
    }

    pub(crate) async fn prepare_pictures(&self, draft: &Draft) -> Result<Pictures, Failure> {
        if draft.pictures.is_empty() {
            return Ok(Pictures::Kept(vec![]));
        }
        if !prompts::keeps_pictures(self.status().server.as_deref()) {
            return Ok(prompts::within(&draft.pictures));
        }
        let mut kept = vec![];
        for picture in &draft.pictures {
            let mut file = self.send_file(prompts::file_of(picture)?).await?;
            file.role = Some(UploadedFileAttachmentRole::Image);
            kept.push(file);
        }
        Ok(Pictures::Kept(kept))
    }

    /// Sends files to the daemon, one after the other, to attach them to a prompt.
    pub async fn attach_files(
        &self,
        files: Vec<File>,
    ) -> Result<Vec<UploadedFileAttachment>, Failure> {
        files.iter().try_for_each(prompts::check_size)?;
        let mut kept = vec![];
        for file in files {
            kept.push(self.send_file(file).await?);
        }
        Ok(kept)
    }

    /// Asks an agent to stop its turn. Until the daemon answers, the agent shows as stopping.
    pub async fn stop_agent(&self, agent: &str) -> Result<(), Failure> {
        let stopping = self.show_stop(agent);
        let answer = self
            .ask(CancelAgentRequestMessage {
                r#type: CancelAgentRequestMessageType::CancelAgentRequest,
                agent_id: agent.into(),
                request_id: None,
            })
            .await;
        drop(stopping);
        match said(answer?.payload.error.clone().flatten()) {
            Some(error) => Err(refused::<CancelAgentRequestMessage>(error)),
            None => Ok(()),
        }
    }

    /// The user has seen that an agent is done or has failed.
    pub async fn clear_attention(&self, agent: &str) -> Result<(), Failure> {
        let seen = ClearAgentAttentionMessage {
            r#type: ClearAgentAttentionMessageType::default(),
            agent_id: ClearAgentAttentionMessageAgentId::Text(agent.into()),
            request_id: None,
        };
        self.ask(seen).await.map(|_| ())
    }

    /// Lets an agent go back to before a message that the provider knows. What the chat loses comes
    /// as news of the chat.
    pub async fn rewind(
        &self,
        agent: &str,
        message: &str,
        mode: AgentRewindMode,
    ) -> Result<(), Failure> {
        let answer = self
            .ask(AgentRewindRequestMessage {
                r#type: AgentRewindRequestMessageType::default(),
                agent_id: agent.into(),
                message_id: message.into(),
                mode,
                request_id: new_id(),
            })
            .await?;
        if answer.payload.ok {
            return Ok(());
        }
        let why = answer.payload.error.clone();
        let why = why.unwrap_or_else(|| "Agent rewind failed".into());
        Err(refused::<AgentRewindRequestMessage>(why))
    }

    /// The commands that the provider of an agent knows. One that does not exist yet has a `setup`.
    pub async fn list_commands(
        &self,
        agent: &str,
        setup: Option<ListProviderFeaturesRequestMessageDraftConfig>,
    ) -> Result<Vec<ListCommandsResponsePayloadCommandsItem>, Failure> {
        let answer = self
            .ask(ListCommandsRequest {
                r#type: ListCommandsRequestType::default(),
                agent_id: agent.into(),
                draft_config: setup,
                request_id: new_id(),
            })
            .await?;
        match answer.payload.error.as_deref() {
            None | Some("") => Ok(answer.payload.commands.clone()),
            Some(why) => Err(refused::<ListCommandsRequest>(why.into())),
        }
    }

    /// Looks for a text in all messages of an agent's chat. `cursor` is where the last page ended.
    pub async fn search_chat(
        &self,
        agent: &str,
        query: &str,
        cursor: Option<i64>,
    ) -> Result<AgentTimelineSearchResponseMessagePayload, Failure> {
        let answer = self
            .ask(AgentTimelineSearchRequestMessage {
                r#type: AgentTimelineSearchRequestMessageType::default(),
                agent_id: agent.into(),
                request_id: new_id(),
                query: query.into(),
                cursor,
            })
            .await?;
        match &answer.payload.error {
            Some(why) => Err(refused::<AgentTimelineSearchRequestMessage>(why.clone())),
            None => Ok(answer.payload.clone()),
        }
    }

    /// All prompts of an agent's chat, also those that are not loaded. Only a daemon that can do
    /// `agentTimelinePromptIndex` tells them.
    pub async fn list_prompts(
        &self,
        agent: &str,
    ) -> Result<AgentTimelineListPromptsResponseMessagePayload, Failure> {
        let answer = self
            .ask(AgentTimelineListPromptsRequestMessage {
                r#type: AgentTimelineListPromptsRequestMessageType::default(),
                agent_id: agent.into(),
                request_id: new_id(),
            })
            .await?;
        match &answer.payload.error {
            Some(why) => Err(refused::<AgentTimelineListPromptsRequestMessage>(
                why.clone(),
            )),
            None => Ok(answer.payload.clone()),
        }
    }

    /// Answers what an agent asked the user. The agent's next update no longer has the question.
    pub async fn answer_request(
        &self,
        agent: &str,
        request: &str,
        response: AgentPermissionResponse,
    ) -> Result<(), Failure> {
        self.ask(AgentPermissionResponseMessage {
            r#type: AgentPermissionResponseMessageType::AgentPermissionResponse,
            agent_id: agent.into(),
            request_id: request.into(),
            response,
        })
        .await
        .map(drop)
    }

    /// The prompts that wait for an agent, for as long as somebody has this.
    pub fn queue(&self, agent: &str) -> Queue {
        let (busy, _) = watch::channel(BTreeSet::new());
        let list = self.sync(AgentQueue {
            agent: agent.into(),
        });
        Queue {
            agent: agent.into(),
            changes: list.changes(),
            list: Arc::new(list),
            client: self.clone(),
            busy: Arc::new(busy),
        }
    }
}

/// The prompts that wait for an agent. A clone is the same queue, so that one can wait for changes
/// while something is done with the other.
#[derive(Clone)]
pub struct Queue {
    agent: String,
    list: Arc<Synced<AgentQueue>>,
    changes: watch::Receiver<Shown<AgentQueue>>,
    client: Client,
    /// The prompts that something is done with right now.
    busy: Arc<watch::Sender<BTreeSet<String>>>,
}

/// Why nothing came of it. It was too late, for example.
pub type Missed = AgentQueueMissReason;

/// Whether the queue shows a change before the daemon agrees to it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Shows {
    AtOnce,
    OnceAgreed,
}

impl Queue {
    /// `pending` has the prompts that nothing can be done with right now.
    pub fn shown(&self) -> Shown<AgentQueue> {
        let server = self.client.status().server;
        if server.is_some() && prompts::require_queue(server.as_deref()).is_err() {
            return Shown {
                status: Status::Ready,
                ..Shown::default()
            };
        }
        let mut shown = self.list.shown();
        shown.pending.extend(self.busy.borrow().iter().cloned());
        shown
    }

    /// Waits until there is something else to see. `None` if the client is closed.
    pub async fn changed(&mut self) -> Option<Shown<AgentQueue>> {
        let mut busy = self.busy.subscribe();
        tokio::select! {
            changed = self.changes.changed() => { changed.ok()?; }
            // It has a sender for as long as this lives.
            _ = busy.changed() => {}
        }
        Some(self.shown())
    }

    /// Tries again now, if the last attempt failed.
    pub fn retry(&self) {
        self.list.retry();
    }

    /// Takes a prompt back, for example to write it anew. `None` if it is gone already or on its
    /// way to the agent.
    pub async fn withdraw(
        &self,
        id: &str,
        shows: Shows,
    ) -> Option<Result<Result<QueuedAgentMessagePayload, Missed>, Failure>> {
        let _busy = self.begin(id)?;
        Some(self.withdraw_now(id, shows).await)
    }

    async fn withdraw_now(
        &self,
        id: &str,
        shows: Shows,
    ) -> Result<Result<QueuedAgentMessagePayload, Missed>, Failure> {
        self.require()?;
        let hide = || {
            let queue = AgentQueue {
                agent: self.agent.clone(),
            };
            self.client.show_early(queue, prompts::withdrawn(id))
        };
        let early = (shows == Shows::AtOnce).then(hide);
        let asked = AgentQueueWithdrawRequestMessage {
            r#type: AgentQueueWithdrawRequestMessageType::AgentQueueWithdrawRequest,
            agent_id: self.agent.clone(),
            message_id: id.into(),
            request_id: String::new(),
        };
        let answer = self.client.ask(asked).await.and_then(|answer| {
            type Asked = AgentQueueWithdrawRequestMessage;
            let payload = &answer.payload;
            if let Some(error) = said(payload.error.clone()) {
                return Err(refused::<Asked>(error));
            }
            if payload.withdrawn {
                let item = payload.item.clone().flatten();
                return item.map(Ok).ok_or_else(broken::<Asked>);
            }
            let reason = payload.reason.flatten();
            reason.map(Err).ok_or_else(broken::<Asked>)
        });
        match (early, &answer) {
            (Some(early), Ok(Ok(_))) => early.agreed(),
            (Some(early), _) => early.undo(),
            // Without this, it would show again until the daemon's next update.
            (None, Ok(Ok(_))) => hide().agreed(),
            (None, _) => {}
        }
        answer
    }

    /// Sends a prompt now, before its turn comes. `None` as for [`Queue::withdraw`].
    pub async fn promote(
        &self,
        id: &str,
        if_working: ActiveTurnBehavior,
    ) -> Option<Result<Result<(), Missed>, Failure>> {
        let _busy = self.begin(id)?;
        Some(self.promote_now(id, if_working).await)
    }

    async fn promote_now(
        &self,
        id: &str,
        if_working: ActiveTurnBehavior,
    ) -> Result<Result<(), Missed>, Failure> {
        self.require()?;
        let is_held = self.list.shown().list.is_some_and(|list| list.about().held);
        let queue = AgentQueue {
            agent: self.agent.clone(),
        };
        let early = self
            .client
            .show_early(queue, prompts::promoted(id, is_held));
        let asked = AgentQueuePromoteRequestMessage {
            r#type: AgentQueuePromoteRequestMessageType::AgentQueuePromoteRequest,
            agent_id: self.agent.clone(),
            message_id: id.into(),
            active_turn_behavior: if_working,
            request_id: String::new(),
        };
        let mut is_ahead = false;
        let answer = self.client.ask(asked).await.and_then(|answer| {
            type Asked = AgentQueuePromoteRequestMessage;
            let payload = &answer.payload;
            if let Some(error) = said(payload.error.clone()) {
                return Err(refused::<Asked>(error));
            }
            if payload.promoted {
                // Daemons before 0.20.2 answer before they send it.
                is_ahead = payload.dispatched_ids.is_none();
                return Ok(Ok(()));
            }
            let reason = payload.reason.flatten();
            reason.map(Err).ok_or_else(broken::<Asked>)
        });
        if is_ahead {
            early.agreed();
        } else {
            early.undo();
        }
        answer
    }

    fn require(&self) -> Result<(), Failure> {
        let Some(server) = self.client.status().server else {
            return Err(Failure::NotAsked("Host disconnected".into()));
        };
        prompts::require_queue(Some(&server))
    }

    /// One thing at a time is done with each prompt.
    fn begin(&self, id: &str) -> Option<Busy> {
        let shown = self.shown();
        let list = shown.list?;
        let item = list.get(id)?;
        if item.state == QueuedAgentMessagePayloadState::Dispatching || shown.pending.contains(id) {
            return None;
        }
        let is_new = self
            .busy
            .send_if_modified(|busy| busy.insert(id.to_owned()));
        is_new.then(|| Busy {
            id: id.into(),
            all: self.busy.clone(),
        })
    }
}

/// Something is done with a prompt until this is dropped.
struct Busy {
    id: String,
    all: Arc<watch::Sender<BTreeSet<String>>>,
}

impl Drop for Busy {
    fn drop(&mut self) {
        self.all.send_if_modified(|busy| busy.remove(&self.id));
    }
}

/// Daemons can also say that there is no error with an empty one.
pub(crate) fn said(error: Option<String>) -> Option<String> {
    error.filter(|error| !error.is_empty())
}

pub(crate) fn refused<A: Ask>(error: String) -> Failure {
    Failure::Refused {
        error,
        code: None,
        request: Some(A::NAME.into()),
        in_answer: true,
    }
}

pub(crate) fn broken<A: Ask>() -> Failure {
    Failure::Broken(A::ANSWER.into())
}
