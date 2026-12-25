//! Reads what OpenCode says about a conversation, and tells the daemon what is new.
//!
//! The events of OpenCode come without a promise: some can be missing after a new connection. So
//! they only show words early and say when to look. What counts is what the server answers then.

use std::collections::HashMap;
use std::future::pending;
use std::sync::Arc;
use std::time::Duration;

use paseo_core::agents::{Answer, Outcome, Usage};
use paseo_core::timeline::Metric;
use serde_json::Value;
use tokio::time::{Instant, sleep, sleep_until, timeout};

use super::super::child::lock;
use super::background::Background;
use super::children::Children;
use super::http::{Events, Failure};
use super::talk::{Ending, State, Talk, Turn, yes};
use super::timeline::{Place, Timeline, Voice};
use super::wire::{self, End, Event, Kind, Message, ModelRef, Problem, Tokens};
use super::{catalog, history, metrics};
use crate::providers::{ProviderError, What};

/// How long the first connection may take.
const CONNECT_LIMIT: Duration = Duration::from_secs(30);
const CONNECT_AGAIN: Duration = Duration::from_millis(100);
/// Several events that come together need one look.
const LOOK_AFTER: Duration = Duration::from_millis(25);
/// How long the end of a stopped turn waits for its last rows.
const LAST_LOOK_LIMIT: Duration = Duration::from_millis(250);
/// How often a turn is looked at if nothing is heard of it, and how often right after a stop.
const TURN_AGAIN: Duration = Duration::from_secs(5);
const STOP_AGAIN: Duration = Duration::from_millis(25);
const STOP_LOOKS: u32 = 80;
const SHELLS_AGAIN: Duration = Duration::from_secs(5);

const UNKNOWN_FAILURE: &str = "OpenCode execution failed";

pub struct Follower {
    talk: Arc<Talk>,
    timeline: Timeline,
    history: Vec<Message>,
    last_answer: Option<Tokens>,
    measured: Vec<Metric>,
    background: Background,
    children: Children,
    /// How much each model can read, by its name.
    limits: HashMap<String, Option<u64>>,
    /// The answer that is being written, and its model.
    step: Option<(String, ModelRef)>,
    /// The number of the last event about the beginning or the end of a turn.
    sequence: u64,
    /// When to look at the conversation.
    look_at: Option<Instant>,
    shells_at: Option<Instant>,
    turn_at: Option<Instant>,
    stop_looks: u32,
}

/// When something is done next, if at all.
async fn at(time: Option<Instant>) {
    match time {
        Some(time) => sleep_until(time).await,
        None => pending().await,
    }
}

/// Which piece of an answer an event is about.
pub fn place(event: &Event, voice: Voice) -> Place<'_> {
    Place {
        message: event.text("assistantMessageID"),
        voice,
        number: event.part("ordinal").unwrap_or_default(),
    }
}

impl Follower {
    /// Reads the conversation so far. Its rows are not told, because the daemon knows them.
    pub async fn new(talk: Arc<Talk>) -> Result<Self, ProviderError> {
        let messages = history::all(&talk.api, &talk.id).await?;
        let mut timeline = Timeline::with(Arc::clone(&talk.binding.tools));
        timeline.read(&messages);
        let mut background = Background::default();
        background.read(&messages);
        Ok(Self {
            last_answer: metrics::last_answer(&messages),
            history: history::keep(&messages),
            talk,
            timeline,
            measured: vec![],
            background,
            children: Children::default(),
            limits: HashMap::new(),
            step: None,
            sequence: 0,
            look_at: None,
            shells_at: None,
            turn_at: None,
            stop_looks: 0,
        })
    }

    /// Connects for the first time.
    pub async fn begin(&mut self) -> Result<Events, ProviderError> {
        let connected = timeout(CONNECT_LIMIT, async {
            let events = self.connect().await?;
            self.catch_up().await?;
            Ok(events)
        });
        connected.await.unwrap_or_else(|_| {
            let why = "OpenCode event stream did not connect in time";
            Err(ProviderError(why.into()))
        })
    }

    /// Goes on until the server ends.
    pub async fn follow(mut self, mut events: Events, ended: impl Future<Output = String>) {
        let talk = Arc::clone(&self.talk);
        let work = async {
            loop {
                let failure = self.listen(&mut events).await;
                tracing::warn!(%failure, "the events of OpenCode were interrupted");
                if let Some(work) = self.background.lose_sight() {
                    lock(&talk.state).tell(What::Background(Some(work)));
                }
                talk.shells.lose_sight();
                events = loop {
                    sleep(CONNECT_AGAIN).await;
                    match self.connect().await {
                        Ok(events) => break events,
                        Err(error) => tracing::warn!(%error, "OpenCode is not reached"),
                    }
                };
                if let Err(error) = self.catch_up().await {
                    tracing::warn!(%error, "what OpenCode did meanwhile is not known yet");
                    self.look_soon();
                }
            }
        };
        tokio::select! {
            why = ended => talk.lose(why),
            () = work => {}
        }
    }

    async fn connect(&mut self) -> Result<Events, ProviderError> {
        let mut events = self.talk.api.events().await?;
        let first = events.next().await?;
        if first["type"] != "server.connected" {
            let why = "OpenCode event stream ended before connecting";
            return Err(ProviderError(why.into()));
        }
        self.timeline.stop_hearing();
        self.children.stop_hearing();
        Ok(events)
    }

    /// Finds out what happened before the connection.
    async fn catch_up(&mut self) -> Result<(), ProviderError> {
        let talk = Arc::clone(&self.talk);
        talk.binding.renew().await?;
        talk.binding.equip().await?;
        self.children.equip(&talk).await?;
        self.look(None).await?;
        self.children.look_at_all(&talk).await?;
        self.look_at_turn().await?;
        self.look_at_shells().await;
        Ok(())
    }

    /// Handles events until the connection breaks.
    async fn listen(&mut self, events: &mut Events) -> Failure {
        let talk = Arc::clone(&self.talk);
        loop {
            let turn_due = tokio::select! {
                event = events.next() => match event {
                    Ok(event) => self.hear(event).await,
                    Err(failure) => return failure,
                },
                () = talk.nudge.notified() => {
                    self.stop_looks = 0;
                    true
                }
                () = at(self.turn_at) => true,
                () = at(self.look_at) => {
                    if let Err(error) = self.look(None).await {
                        tracing::warn!(%error, "the conversation in OpenCode was not read");
                    }
                    false
                }
                () = at(self.children.look_at) => {
                    self.children.look(&talk).await;
                    false
                }
                () = at(self.shells_at) => {
                    self.look_at_shells().await;
                    false
                }
                () = talk.shells.doubted.notified() => {
                    self.look_at_shells().await;
                    false
                }
            };
            if turn_due && let Err(error) = self.look_at_turn().await {
                tracing::warn!(%error, "the turn in OpenCode is not known, and is looked at again");
            }
            self.plan_turn(turn_due);
        }
    }

    fn look_soon(&mut self) {
        let soon = Instant::now() + LOOK_AFTER;
        self.look_at.get_or_insert(soon);
    }

    /// A turn is looked at again until it is over, even if nothing is heard of it.
    fn plan_turn(&mut self, looked: bool) {
        let turn = lock(&self.talk.state).turn.clone();
        let Some(turn) = turn else {
            self.turn_at = None;
            return;
        };
        if looked || self.turn_at.is_none() {
            let stops = turn.interrupted && self.stop_looks < STOP_LOOKS;
            self.stop_looks += u32::from(stops);
            let wait = if stops { STOP_AGAIN } else { TURN_AGAIN };
            self.turn_at = Some(Instant::now() + wait);
        }
    }

    /// `true` if the turn has to be looked at.
    async fn hear(&mut self, event: Value) -> bool {
        let event: Event = match serde_json::from_value(event) {
            Ok(event) => event,
            Err(error) => {
                tracing::debug!(%error, "an event of OpenCode was not understood");
                return false;
            }
        };
        self.children.hear(&self.talk, &event);
        if event.kind.starts_with("shell.") {
            self.shells_at = Some(Instant::now());
            return false;
        }
        let own = |id: Option<&str>| id == Some(&*self.talk.id);
        if event.kind == "form.created" {
            let form = event.data.get("form");
            if own(form.and_then(|form| form.get("sessionID")?.as_str())) {
                self.look_soon();
            }
            return false;
        }
        if !own(event.data.get("sessionID").and_then(Value::as_str)) {
            return false;
        }
        match event.kind.as_str() {
            "session.text.started" => return self.hear_words(&event, Voice::Text, true),
            "session.text.delta" => return self.hear_words(&event, Voice::Text, false),
            "session.reasoning.started" => return self.hear_words(&event, Voice::Reasoning, true),
            "session.reasoning.delta" => return self.hear_words(&event, Voice::Reasoning, false),
            "permission.replied" => {
                let denied = event.text("reply") == "reject";
                self.answered(event.text("requestID"), denied);
            }
            "form.replied" => self.answered(event.text("id"), false),
            "form.cancelled" => self.answered(event.text("id"), true),
            "session.step.started" => {
                let id = event.text("assistantMessageID").to_owned();
                self.step = event.part("model").map(|model| (id, model));
            }
            "session.step.ended" | "session.step.failed" => self.count(&event).await,
            _ => {}
        }
        self.look_soon();
        self.hear_turn(&event)
    }

    fn hear_words(&mut self, event: &Event, voice: Voice, begins: bool) -> bool {
        let has_form = |state: &State| state.turn.as_ref().is_some_and(|turn| turn.form);
        if voice == Voice::Text && has_form(&lock(&self.talk.state)) {
            return false;
        }
        let place = place(event, voice);
        if begins {
            self.timeline.begins(place);
        } else if let Some(item) = self.timeline.hears(place, event.text("delta")) {
            lock(&self.talk.state).show(item);
        }
        false
    }

    /// Somebody else answered a request.
    fn answered(&self, id: &str, denied: bool) {
        let mut state = lock(&self.talk.state);
        if state.requests.settle_unasked(id) {
            let answer = match denied {
                true => Answer::Deny {
                    selected_action_id: None,
                    message: None,
                    interrupt: None,
                },
                false => yes(),
            };
            state.tell(What::Answered {
                request: id.into(),
                answer,
            });
        }
    }

    /// `true` if the event is about the beginning or the end of a turn.
    fn hear_turn(&mut self, event: &Event) -> bool {
        let Some(what) = event.kind.strip_prefix("session.execution.") else {
            return false;
        };
        let number = event.durable.map_or(0, |durable| durable.seq);
        if number <= self.sequence {
            return false;
        }
        self.sequence = number;
        let ending = match what {
            "started" => {
                self.limits.clear();
                self.step = None;
                None
            }
            "succeeded" => Some(Ending::Succeeded),
            "failed" => Some(Ending::Failed(event.part("error").unwrap_or_default())),
            // OpenCode goes on with such a turn when it starts again, unless the user ended it.
            "interrupted" if event.text("reason") != "shutdown" => Some(Ending::Interrupted),
            _ => None,
        };
        let mut state = lock(&self.talk.state);
        // The event can be from the turn before.
        if state
            .turn
            .as_ref()
            .is_some_and(|turn| turn.began <= event.created)
        {
            state.ending = ending;
        }
        state.revision += 1;
        // An old event must not begin a turn that is already over.
        let idle = state.session.time.idle.unwrap_or_default();
        let unasked = what == "started" && state.turn.is_none() && event.created > idle;
        drop(state);
        if unasked {
            self.talk.adopt_turn();
        }
        true
    }

    /// Tells how much the model has read.
    async fn count(&mut self, event: &Event) {
        let id = event.text("assistantMessageID");
        let step = self.step.take_if(|(step, _)| step == id);
        let Some(tokens) = event.part::<Tokens>("tokens") else {
            return;
        };
        let (model, usage) = {
            let state = lock(&self.talk.state);
            (state.session.model.clone(), state.usage())
        };
        // After a new connection the beginning of the step may be missing.
        let model = step.map(|(_, model)| model).or(model);
        let limit = match model {
            Some(model) => self.limit(&model).await,
            None => None,
        };
        lock(&self.talk.state).tell(What::Used(Usage {
            context_window_used_tokens: Some(tokens.sum()),
            context_window_max_tokens: limit,
            ..usage
        }));
    }

    async fn limit(&mut self, model: &ModelRef) -> Option<u64> {
        let name = model.name();
        if let Some(limit) = self.limits.get(&name) {
            return *limit;
        }
        let talk = &self.talk;
        let models = match catalog::models(&talk.api, &talk.cwd).await {
            Ok(models) => models,
            Err(error) => {
                tracing::warn!(%error, "how much a model can read is not known");
                return None;
            }
        };
        let found = models
            .iter()
            .find(|known| known.provider == model.provider && known.id == model.id);
        let limit = found.map(|model| model.limit.context);
        self.limits.insert(name, limit);
        limit
    }

    /// Reads what is new in the conversation, and tells it. `limit` is for the reading.
    async fn look(&mut self, limit: Option<Duration>) -> Result<(), ProviderError> {
        self.look_at = None;
        let talk = Arc::clone(&self.talk);
        let choices = lock(&talk.state).choices;
        let read = async {
            let (permissions, forms) = (talk.path("/permission"), talk.path("/form"));
            tokio::try_join!(
                talk.read_session(),
                history::sync(&talk.api, &talk.id, &self.history),
                talk.api
                    .get::<wire::Answer<Vec<wire::Permission>>>(&permissions, &[]),
                talk.api.get::<wire::Answer<Vec<wire::Form>>>(&forms, &[]),
            )
        };
        let read = match limit {
            Some(limit) => timeout(limit, read)
                .await
                .map_err(|_| ProviderError("OpenCode took too long".into()))?,
            None => read.await,
        };
        let (session, (messages, start), permissions, forms) = read?;
        lock(&talk.state).renew(session, choices);
        let new = messages.get(start..).unwrap_or_default();
        for step in self.timeline.read(new) {
            let item = talk.row(step).await;
            lock(&talk.state).show(item);
        }
        if self.background.read(new) {
            self.shells_at = Some(Instant::now());
        }
        self.last_answer = metrics::last_answer(&messages).or(self.last_answer);
        self.history = history::keep(&messages);
        self.measure();
        talk.take_requests(&talk.id, permissions.data, forms.data)
            .await;
        Ok(())
    }

    fn measure(&mut self) {
        let state = lock(&self.talk.state);
        let measured = metrics::of_session(&state.session, self.last_answer);
        if measured != self.measured {
            state.tell(What::Measured(measured.clone()));
            self.measured = measured;
        }
    }

    async fn look_at_shells(&mut self) {
        self.shells_at = None;
        let Talk { api, id, cwd, .. } = &*self.talk;
        let folder = [("location[directory]", cwd.as_str())];
        let shells = api.get::<wire::Answer<Vec<wire::Shell>>>("/api/shell", &folder);
        match shells.await {
            Ok(shells) => {
                if let Some(work) = self.background.compare(shells.data, id) {
                    self.talk.shells.list(&work);
                    lock(&self.talk.state).tell(What::Background(Some(work)));
                }
                if !self.background.goes_on() {
                    return;
                }
            }
            Err(error) => tracing::warn!(%error, "the background commands are not known"),
        }
        self.shells_at = Some(Instant::now() + SHELLS_AGAIN);
    }

    /// Finds out whether a turn began or ended.
    async fn look_at_turn(&mut self) -> Result<(), ProviderError> {
        // Again if something happened meanwhile.
        while !self.settle_turn().await? {}
        Ok(())
    }

    /// `false` if the answers were old when they arrived.
    async fn settle_turn(&mut self) -> Result<bool, ProviderError> {
        let talk = Arc::clone(&self.talk);
        let revision = lock(&talk.state).revision;
        let is_old = || lock(&talk.state).revision != revision;
        let active = talk
            .api
            .get::<wire::Answer<HashMap<String, Value>>>("/api/session/active", &[])
            .await?;
        if is_old() {
            return Ok(false);
        }
        if active.data.contains_key(&talk.id) {
            talk.adopt_turn();
            return Ok(true);
        }
        let (turn, ending) = {
            let state = lock(&talk.state);
            (state.turn.clone(), state.ending.clone())
        };
        let Some(turn) = turn.filter(|turn| turn.accepted) else {
            return Ok(true);
        };
        let ending = match ending {
            Some(ending) => ending,
            None => {
                let ending = self.saved_ending(&turn).await?;
                if is_old() {
                    return Ok(false);
                }
                match ending {
                    Some(ending) => ending,
                    None => return Ok(true),
                }
            }
        };
        let outcome = match ending {
            Ending::Succeeded => {
                // Whoever hears that the turn is over has to have all of its rows.
                self.look(None).await?;
                if is_old() {
                    return Ok(false);
                }
                if turn.form && !self.timeline.has_formed() {
                    let why = "OpenCode finished without submitting the required structured output";
                    Outcome::Failed {
                        error: why.into(),
                        code: None,
                        details: None,
                    }
                } else {
                    Outcome::Completed {
                        usage: Some(lock(&talk.state).usage()),
                        metrics: metrics::of_last_turn(&self.history),
                    }
                }
            }
            ending => {
                // The user should not wait for a stop.
                if let Err(error) = self.look(Some(LAST_LOOK_LIMIT)).await {
                    tracing::warn!(%error, "the last rows of a turn come later");
                    self.look_soon();
                }
                match ending {
                    Ending::Failed(problem) => failed(problem),
                    _ => Outcome::Canceled {
                        reason: "OpenCode interrupted execution".into(),
                    },
                }
            }
        };
        talk.end_turn(&turn.id, outcome);
        Ok(true)
    }

    /// How the turn ended, as the conversation says. `None` if it goes on.
    async fn saved_ending(&self, turn: &Turn) -> Result<Option<Ending>, ProviderError> {
        let talk = &self.talk;
        let choices = lock(&talk.state).choices;
        let session = talk.read_session().await?;
        let over = Talk::is_over(&session, turn);
        lock(&talk.state).renew(session, choices);
        Ok(match over {
            None => (turn.denied || turn.interrupted).then_some(Ending::Interrupted),
            Some(End::Succeeded) => Some(Ending::Succeeded),
            Some(End::Interrupted) => Some(Ending::Interrupted),
            Some(End::Failed) => {
                let newest = history::newest(&talk.api, &talk.id, "5").await?;
                Some(Ending::Failed(problem(&newest)))
            }
        })
    }
}

/// Why the last turn failed. The newest message is the first one.
fn problem(newest: &[Message]) -> Problem {
    let mut ended = false;
    for message in newest {
        let error = match &message.kind {
            Kind::Idle { .. } if ended => break,
            Kind::Idle { error, .. } => {
                ended = true;
                error
            }
            Kind::Assistant(answer) => &answer.error,
            Kind::User { .. } => break,
            _ => &None,
        };
        if let Some(error) = error.as_ref().filter(|error| !error.message.is_empty()) {
            return error.clone();
        }
    }
    Problem::default()
}

fn failed(problem: Problem) -> Outcome {
    let status = problem.status.filter(|status| (400..600).contains(status));
    let kind = Some(problem.kind).filter(|kind| !kind.is_empty());
    let error = match problem.message.is_empty() {
        true => UNKNOWN_FAILURE.into(),
        false => problem.message,
    };
    Outcome::Failed {
        error,
        code: status.map(|status| status.to_string()).or(kind),
        details: None,
    }
}
