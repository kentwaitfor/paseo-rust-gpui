//! One agent with an open conversation: its turns, the messages that wait for them, and what the
//! provider sends.

use std::collections::HashMap;
use std::sync::Arc;
use std::time::{Duration, Instant};

use paseo_core::agents::{Agent, Answer, Outcome, Request};
use paseo_core::timeline::{Grouping, History, Item, Metric};
use tokio::sync::{Mutex, mpsc, watch};
use uuid::Uuid;

use super::{AgentError, Message, Queued, When, now};
use crate::providers::{Event, Handle, What};
use crate::updates::{News, Stream, Update, Updates};

/// How long a provider may take to stop a turn. After that the turn counts as over.
const STOP_LIMIT: Duration = Duration::from_secs(2);

pub struct Live {
    /// Changes are published while this is locked, so that all listeners see one order.
    pub state: Mutex<State>,
    pub handle: Box<dyn Handle>,
    /// Told when a turn ends or the agent asks something.
    pub changed: watch::Sender<()>,
    /// Held while a message goes to the provider, so that messages keep their order.
    lane: Mutex<()>,
}

pub struct State {
    pub agent: Agent,
    pub history: History,
    grouping: Grouping,
    /// Messages that were accepted, by the id the client gave them.
    accepted: HashMap<String, Accepted>,
    /// Messages for the next turn.
    queue: Vec<Message>,
    /// The user stopped the agent, so the queue waits for their next message.
    held: bool,
    /// Requests whose answer is on its way to the provider. The agent no longer shows them.
    answering: HashMap<String, Request>,
    updates: Arc<Updates>,
}

struct Accepted {
    message: Message,
    when: When,
    queued: Option<Queued>,
}

impl Live {
    pub fn new(agent: Agent, handle: Box<dyn Handle>, updates: Arc<Updates>) -> Self {
        Self {
            state: Mutex::new(State {
                agent,
                history: History::new(Uuid::new_v4().to_string()),
                grouping: Grouping::default(),
                accepted: HashMap::new(),
                queue: vec![],
                held: false,
                answering: HashMap::new(),
                updates,
            }),
            handle,
            changed: watch::Sender::new(()),
            lane: Mutex::default(),
        }
    }

    /// Takes a message. A message that was accepted before is not delivered again.
    pub async fn send(
        self: &Arc<Self>,
        message: Message,
        when: When,
    ) -> Result<Option<Queued>, AgentError> {
        if when == When::Next {
            return self.queue(message).await;
        }
        let _lane = self.lane.lock().await;
        let running = {
            let state = self.state.lock().await;
            if let Some(known) = state.accepted_before(&message, when)? {
                return Ok(known);
            }
            state.agent.turn().map(|turn| turn.id.clone())
        };
        if let Some(turn) = running {
            if when == When::Now && self.steer(&turn, &message).await? {
                let mut state = self.state.lock().await;
                state.accept(&message, when, None);
                state.held = false;
                state.flush();
                state.record(message.item(), Some(&turn));
                state.publish_agent();
                state.publish_agent();
                return Ok(None);
            }
            self.make_room(&turn).await?;
        }
        {
            let mut state = self.state.lock().await;
            state.accept(&message, when, None);
            state.held = false;
        }
        self.start(vec![message]).await?;
        Ok(None)
    }

    async fn steer(&self, turn: &str, message: &Message) -> Result<bool, AgentError> {
        Ok(self.handle.can_steer() && self.handle.steer(turn, &message.text).await?)
    }

    /// Stops the turn for the message that takes its place.
    async fn make_room(&self, turn: &str) -> Result<(), AgentError> {
        {
            let mut state = self.state.lock().await;
            if state.agent.turn().is_some() {
                state.agent.expect_turn();
                state.publish_agent();
            }
        }
        let stopped = self.stop(turn).await;
        if stopped.is_err() {
            self.state.lock().await.expect_no_turn();
            self.changed.send_replace(());
        }
        stopped
    }

    async fn queue(self: &Arc<Self>, message: Message) -> Result<Option<Queued>, AgentError> {
        let queued = {
            let mut state = self.state.lock().await;
            if let Some(known) = state.accepted_before(&message, When::Next)? {
                return Ok(known);
            }
            let queued = Queued {
                message_id: message.id.clone(),
                guidance: guidance(state.agent.works(), self.handle.can_steer()),
            };
            state.accept(&message, When::Next, Some(queued.clone()));
            state.queue.push(message);
            state.held = false;
            queued
        };
        self.start_queued_soon();
        Ok(Some(queued))
    }

    /// Not `async`, because [`Live::start_queued`] comes back here through the end of its turn.
    fn start_queued_soon(self: &Arc<Self>) {
        tokio::spawn(Arc::clone(self).start_queued());
    }

    /// Starts a turn with everything that waits, unless the agent has a turn already. The end of
    /// that turn comes back here.
    async fn start_queued(self: Arc<Self>) {
        let _lane = self.lane.lock().await;
        let messages = {
            let mut state = self.state.lock().await;
            if state.agent.turn().is_some() {
                return;
            }
            if state.held || state.queue.is_empty() {
                state.expect_no_turn();
                self.changed.send_replace(());
                return;
            }
            std::mem::take(&mut state.queue)
        };
        if let Err(error) = self.start(messages).await {
            // The agent shows the error, and nobody waits for this answer.
            tracing::warn!(%error, "a queued message was not delivered");
        }
    }

    /// Starts a turn. Only called with the lane held and no turn running.
    async fn start(self: &Arc<Self>, messages: Vec<Message>) -> Result<(), AgentError> {
        let turn = Uuid::new_v4().to_string();
        {
            let mut state = self.state.lock().await;
            let at = now();
            state.agent.start(turn.clone(), &at)?;
            for message in &messages {
                state.record(message.item(), Some(&turn));
            }
            state.publish_agent();
            state.publish_news(Some(&turn), at, News::Started);
            state.publish_agent();
        }
        let texts: Vec<_> = messages.iter().map(|message| &*message.text).collect();
        if let Err(error) = self.handle.prompt(&turn, &texts.join("\n\n")).await {
            let error_text = error.to_string();
            self.end(&turn, Outcome::Failed { error: error_text }).await;
            return Err(error.into());
        }
        Ok(())
    }

    /// Stops what the agent does. Messages that wait stay where they are until the next one.
    pub async fn cancel(&self) -> Result<(), AgentError> {
        let turn = {
            let mut state = self.state.lock().await;
            state.held = !state.queue.is_empty();
            state.agent.turn().map(|turn| turn.id.clone())
        };
        match turn {
            Some(turn) => self.stop(&turn).await,
            None => Ok(()),
        }
    }

    async fn stop(&self, turn: &str) -> Result<(), AgentError> {
        let mut changed = self.changed.subscribe();
        self.handle.interrupt(turn).await?;
        let over = async {
            // `self` keeps the sender, so waiting for a change cannot fail.
            while self.runs(turn).await && changed.changed().await.is_ok() {}
        };
        if tokio::time::timeout(STOP_LIMIT, over).await.is_err() {
            tracing::warn!(turn, "the provider did not stop the turn in time");
            let reason = "interrupted".into();
            self.state
                .lock()
                .await
                .end(turn, Outcome::Canceled { reason });
            self.changed.send_replace(());
        }
        Ok(())
    }

    async fn runs(&self, turn: &str) -> bool {
        let state = self.state.lock().await;
        state.agent.turn().is_some_and(|current| current.id == turn)
    }

    /// Passes on the user's answer.
    pub async fn answer(&self, request: &str, answer: &Answer) -> Result<(), AgentError> {
        {
            let mut state = self.state.lock().await;
            if state.answering.contains_key(request) {
                return Err(AgentError::AlreadyAnswered);
            }
            let asked = state.agent.answered(request, &now());
            let asked = asked.ok_or_else(|| AgentError::NoRequest(request.into()))?;
            state.answering.insert(request.into(), asked);
        }
        // Clients hear about the answer with the provider's own event.
        let passed = self.handle.answer(request, answer).await;
        let mut state = self.state.lock().await;
        let asked = state.answering.remove(request);
        if let (Err(_), Some(asked), Some(_)) = (&passed, asked, state.agent.turn()) {
            // The user can try again.
            state.agent.ask(asked, &now());
            state.publish_agent();
        }
        Ok(passed?)
    }

    /// Takes over what the provider sends until its conversation closes.
    pub async fn follow(self: Arc<Self>, mut events: mpsc::Receiver<Event>) {
        loop {
            let due = self.state.lock().await.grouping.due();
            let event = tokio::select! {
                event = events.recv() => event,
                () = wait_until(due) => {
                    self.state.lock().await.flush();
                    continue;
                }
            };
            let Some(Event { turn, what }) = event else {
                self.closed().await;
                return;
            };
            match what {
                What::Item(item) => self.state.lock().await.group(item, turn),
                What::Ended(outcome) => self.end(&turn, outcome).await,
                What::Asked(request) => {
                    let mut state = self.state.lock().await;
                    let at = now();
                    state.flush();
                    state.agent.ask(request.clone(), &at);
                    state.publish_agent();
                    state.publish_news(Some(&turn), at, News::Asked(request));
                    self.changed.send_replace(());
                }
                What::Answered { request, answer } => {
                    let mut state = self.state.lock().await;
                    let at = now();
                    state.flush();
                    state.agent.answered(&request, &at);
                    state.publish_agent();
                    state.publish_news(Some(&turn), at, News::Answered { request, answer });
                }
            }
        }
    }

    /// A provider that stops in the middle of a turn must not look busy forever.
    async fn closed(&self) {
        let mut state = self.state.lock().await;
        state.held = true;
        if let Some(turn) = state.agent.turn().map(|turn| turn.id.clone()) {
            let error = "The provider stopped before it finished".into();
            state.end(&turn, Outcome::Failed { error });
        }
        self.changed.send_replace(());
    }

    async fn end(self: &Arc<Self>, turn: &str, outcome: Outcome) {
        let mut state = self.state.lock().await;
        let waiting = !state.held && !state.queue.is_empty();
        if waiting && state.agent.turn().is_some_and(|current| current.id == turn) {
            state.agent.expect_turn();
            self.start_queued_soon();
        }
        state.end(turn, outcome);
        self.changed.send_replace(());
    }
}

async fn wait_until(due: Option<Instant>) {
    match due {
        Some(due) => tokio::time::sleep_until(due.into()).await,
        None => std::future::pending().await,
    }
}

impl State {
    /// What was said about a message that came before, if it did.
    fn accepted_before(
        &self,
        message: &Message,
        when: When,
    ) -> Result<Option<Option<Queued>>, AgentError> {
        match self.accepted.get(&message.id) {
            Some(known) if known.message == *message && known.when == when => {
                Ok(Some(known.queued.clone()))
            }
            Some(_) => Err(AgentError::KeyConflict),
            None => Ok(None),
        }
    }

    fn accept(&mut self, message: &Message, when: When, queued: Option<Queued>) {
        let accepted = Accepted {
            message: message.clone(),
            when,
            queued,
        };
        self.accepted.insert(message.id.clone(), accepted);
    }

    fn group(&mut self, item: Item, turn: String) {
        for (item, turn) in self.grouping.add(item, Some(turn), Instant::now()) {
            self.record(item, turn.as_deref());
        }
    }

    fn flush(&mut self) {
        for (item, turn) in self.grouping.flush(Instant::now()) {
            self.record(item, turn.as_deref());
        }
    }

    fn record(&mut self, item: Item, turn: Option<&str>) {
        let at = now();
        let seq = self
            .history
            .append(&self.agent.provider, item.clone(), turn, &at);
        let epoch = self.history.epoch.clone();
        self.publish_news(turn, at, News::Row { item, seq, epoch });
    }

    fn end(&mut self, turn: &str, outcome: Outcome) {
        self.flush();
        let at = now();
        if !self.agent.end(turn, &outcome, &at) {
            return;
        }
        let too_late = match &outcome {
            Outcome::Completed { .. } => None,
            Outcome::Failed { .. } => Some("Turn failed"),
            Outcome::Canceled { .. } => Some("Interrupted"),
        };
        let withdrawn = self.agent.withdraw_requests();
        for (request, why) in withdrawn.into_iter().zip(std::iter::repeat(too_late)) {
            let Some(why) = why else { continue };
            let news = News::Answered {
                request: request.id,
                answer: Answer::too_late(why),
            };
            self.publish_news(Some(turn), at.clone(), news);
        }
        let mut metrics = vec![];
        match &outcome {
            Outcome::Completed { .. } => {
                let model = self.agent.model();
                metrics.extend(model.map(|model| Metric {
                    label: "Model".into(),
                    value: model.into(),
                }));
                self.history.set_metrics(turn, metrics.clone());
            }
            Outcome::Failed { error } => {
                let error = Some(error.trim()).filter(|error| !error.is_empty());
                let text = format!("[System Error] {}", error.unwrap_or("Provider run failed"));
                let message_id = None;
                self.record(Item::AssistantMessage { text, message_id }, None);
            }
            Outcome::Canceled { .. } => {}
        }
        let next_turn = self.agent.next_turn();
        // An agent that goes straight on has not changed for those who watch it.
        if !next_turn {
            self.publish_agent();
        }
        let news = News::Ended {
            outcome,
            metrics,
            next_turn,
        };
        self.publish_news(Some(turn), at, news);
    }

    fn expect_no_turn(&mut self) {
        if self.agent.expect_no_turn(&now()) {
            self.publish_agent();
        }
    }

    pub fn publish_agent(&self) {
        self.updates
            .publish(Update::Agent(Box::new(self.agent.clone())));
    }

    fn publish_news(&self, turn: Option<&str>, at: String, news: News) {
        self.updates.publish(Update::Stream(Box::new(Stream {
            agent: self.agent.id.clone(),
            provider: self.agent.provider.clone(),
            turn: turn.map(str::to_owned),
            at,
            news,
        })));
    }
}

/// Tells whoever queued a message what happens to it. Agents read this too, so it names the
/// protocol's words.
fn guidance(running: bool, can_steer: bool) -> String {
    if !running {
        return "The agent is idle, so your message starts a turn now.".into();
    }
    let follow_up = if can_steer {
        r#"If the message cannot wait, send a short follow-up with activeTurnBehavior "steer" (it joins the running turn) or "interrupt" (it stops the turn and starts a new one)."#
    } else {
        r#"If the message cannot wait, send a short follow-up with activeTurnBehavior "interrupt" (it stops the turn and starts a new one). This agent's provider cannot steer, so "steer" also waits until the current turn ends."#
    };
    format!(
        "Queued, not delivered yet. The agent is working and reads your message when its current \
         turn ends. {follow_up} The follow-up carries this message ahead of it, so do not send \
         this message again."
    )
}
