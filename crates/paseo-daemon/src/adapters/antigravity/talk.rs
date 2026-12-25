//! An open conversation with Antigravity: passes messages between its program and the daemon.

use std::path::PathBuf;
use std::sync::{Arc, Mutex, Weak};
use std::time::{Duration, Instant};

use futures_util::future::BoxFuture;
use paseo_core::agents::{Answer, Change, Command, Prompt};
use serde_json::{Map, Value, json};
use tokio::sync::{Notify, mpsc, oneshot, watch};

use super::conversation::{Conversation, Happened, State};
use super::setup::{ASKS, FULL_ACCESS};
use super::subagents::Subagents;
use super::{CLOSE_LIMIT, ended, not_offered, refused};
use crate::adapters::acp::offer::{MODE, MODEL, THINKING};
use crate::adapters::acp::server::{Incoming, Server};
use crate::adapters::acp::talk::block;
use crate::adapters::child::{Refusal, lock};
use crate::providers::{Changed, Event, Handle, ProviderError};

/// How long the agent may take to stop a turn before it is ended by force.
const STOP_LIMIT: Duration = Duration::from_secs(10);
/// How long to wait for the first list of commands.
const COMMANDS_LIMIT: Duration = Duration::from_secs(1);

/// Gets the answer when the agent opened the conversation, or did not.
type Opened = oneshot::Sender<Result<(), Refusal>>;

pub struct Talk {
    server: Server,
    /// The agent repeats an earlier conversation before it says that it is open.
    repeats_first: bool,
    conversation: Mutex<Conversation>,
    /// Waits for the agent to open the conversation: the request's number, and who gets the answer.
    opening: Mutex<Option<(u64, Opened)>>,
    /// Weak, so that the events end when the program does. The daemon then opens the conversation
    /// again for the next message.
    events: mpsc::WeakSender<Event>,
    /// Why there can be no more turns.
    over: Mutex<Option<String>>,
    /// Told after everything that happened.
    heard: watch::Sender<()>,
    /// Told when the turn may be over at another time than before.
    wake: Arc<Notify>,
}

/// What a conversation is opened with.
pub struct Start {
    pub server: Server,
    pub repeats_first: bool,
    pub conversation: Conversation,
}

/// What the user chose for a conversation.
pub struct Wanted {
    pub model: Option<String>,
    pub mode: Option<String>,
    pub thinking: Option<String>,
    pub options: Map<String, Value>,
}

/// One of the things that the agent lets the user choose, and the choice.
#[derive(Debug, Clone, PartialEq)]
struct Choice {
    what: What,
    value: Value,
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum What {
    Mode,
    Model,
    Thinking,
    /// The option with this name.
    Other(String),
}

impl What {
    fn name(&self) -> &str {
        match self {
            Self::Mode => "mode",
            Self::Model => "model",
            Self::Thinking => "thinking",
            Self::Other(_) => "setting",
        }
    }

    /// The agent's name for it. `None` if it has no such option.
    fn option(&self, conversation: &Conversation) -> Option<String> {
        let category = match self {
            Self::Mode => MODE,
            Self::Model => MODEL,
            Self::Thinking => THINKING,
            Self::Other(name) => return Some(name.clone()),
        };
        let option = conversation.offer.option(category, None)?;
        option["id"].as_str().map(Into::into)
    }
}

impl Talk {
    /// Listens from now on. The conversation still has to be opened.
    pub fn new(
        start: Start,
        incoming: mpsc::UnboundedReceiver<Incoming>,
    ) -> (Arc<Self>, mpsc::Receiver<Event>) {
        let (sender, events) = mpsc::channel(256);
        let wake = Arc::new(Notify::new());
        let talk = Arc::new(Self {
            server: start.server,
            repeats_first: start.repeats_first,
            conversation: Mutex::new(start.conversation),
            opening: Mutex::default(),
            events: sender.downgrade(),
            over: Mutex::default(),
            heard: watch::Sender::default(),
            wake: Arc::clone(&wake),
        });
        tokio::spawn(listen(Arc::downgrade(&talk), incoming, wake, sender));
        (talk, events)
    }

    pub fn look<T>(&self, at: impl FnOnce(&Conversation) -> T) -> T {
        at(&lock(&self.conversation))
    }

    /// Opens a new conversation, or goes on with `earlier`.
    pub async fn open(
        &self,
        mut params: Value,
        earlier: Option<&str>,
    ) -> Result<(), ProviderError> {
        let method = match earlier {
            None => "session/new",
            Some(earlier) => {
                params["sessionId"] = earlier.into();
                lock(&self.conversation).resume(earlier, false);
                "session/load"
            }
        };
        let (sender, opened) = oneshot::channel();
        let number = self.server.next_number();
        *lock(&self.opening) = Some((number, sender));
        let sent = self.server.ask_in_order(number, method, &params);
        sent.map_err(|error| self.failed(error))?;
        let opened = opened.await.unwrap_or(Err(Refusal::Ended));
        opened.map_err(|error| self.failed(error))
    }

    /// Gives the conversation what the user chose for it.
    pub async fn configure(&self, wanted: Wanted) -> Result<(), ProviderError> {
        let own = [
            (What::Model, wanted.model),
            (What::Mode, wanted.mode),
            (What::Thinking, wanted.thinking),
        ];
        let own = own.into_iter();
        let own = own.filter_map(|(what, value)| Some((what, value?.into())));
        let options = wanted.options.into_iter();
        let options = options.map(|(name, value)| (What::Other(name), value));
        let all = own.chain(options);
        let all = all.map(|(what, value)| Choice { what, value }).collect();
        for choice in self.in_order(all) {
            self.choose(choice).await?;
        }
        Ok(())
    }

    /// One choice can undo another. The agent lists the one that decides first.
    fn in_order(&self, mut choices: Vec<Choice>) -> Vec<Choice> {
        self.look(|conversation| {
            choices.sort_by_key(|choice| {
                let option = choice.what.option(conversation);
                let at = option.and_then(|option| conversation.offer.position(&option));
                at.unwrap_or(usize::MAX)
            });
        });
        choices
    }

    async fn choose(&self, choice: Choice) -> Result<(), ProviderError> {
        if choice.what == What::Model
            && let Some((model, level)) = self.old_model(&choice.value)
        {
            self.set(&What::Model, &model.into()).await?;
            let (levels, _) = self.look(Conversation::levels);
            if levels.iter().any(|known| known.id == level) {
                self.set(&What::Thinking, &level.into()).await?;
            }
            return Ok(());
        }
        if choice.what == What::Mode {
            return self.set_mode(&choice.value).await;
        }
        self.set(&choice.what, &choice.value).await
    }

    async fn set_mode(&self, mode: &Value) -> Result<(), ProviderError> {
        let all = mode == FULL_ACCESS;
        let had_all = self.look(|talk| talk.state().mode.as_deref() == Some(FULL_ACCESS));
        if !all && !had_all {
            return self.set(&What::Mode, mode).await;
        }
        lock(&self.conversation).allow_all(false);
        let own = if all { ASKS.into() } else { mode.clone() };
        let is_in = || self.look(|talk| talk.offer.first_mode().map(Value::from));
        if is_in().as_ref() != Some(&own) {
            self.set(&What::Mode, &own).await?;
        }
        if is_in().as_ref() != Some(&own) {
            let own = own.as_str().unwrap_or_default();
            let error = format!("ACP agent did not switch to mode '{own}'");
            return Err(ProviderError(error));
        }
        lock(&self.conversation).allow_all(all);
        Ok(())
    }

    /// Older versions of Paseo had a model of its own for every level, such as `gemini-high`.
    fn old_model(&self, model: &Value) -> Option<(String, String)> {
        const LEVELS: [&str; 5] = ["xhigh", "high", "medium", "low", "minimal"];
        let (name, level) = model.as_str()?.rsplit_once('-')?;
        let has = |model: &str| self.look(|talk| talk.offer.takes(MODEL, model));
        let is_old = LEVELS.contains(&level) && !has(model.as_str()?) && has(name);
        is_old.then(|| (name.into(), level.into()))
    }

    async fn set(&self, what: &What, value: &Value) -> Result<(), ProviderError> {
        let (session, option, lists_modes) = self.look(|conversation| {
            let option = what.option(conversation);
            let lists_modes = conversation.offer.lists_modes();
            (conversation.session().to_owned(), option, lists_modes)
        });
        let Some(option) = option else {
            if let (What::Mode, Some(mode), true) = (what, value.as_str(), lists_modes) {
                let params = json!({ "sessionId": session, "modeId": mode });
                let set = self.server.ask("session/set_mode", params).await;
                set.map_err(|error| self.failed(error))?;
                lock(&self.conversation).offer.set_mode(mode);
                return Ok(());
            }
            return Err(ProviderError(format!(
                "ACP session does not expose {} configuration",
                what.name()
            )));
        };
        let mut params = json!({ "sessionId": session, "configId": option });
        match value {
            Value::Null => {
                let error = format!("ACP configuration {option} cannot be cleared");
                return Err(ProviderError(error));
            }
            Value::Bool(value) => {
                params["type"] = "boolean".into();
                params["value"] = (*value).into();
            }
            Value::String(value) => params["value"] = value.as_str().into(),
            other => params["value"] = other.to_string().into(),
        }
        let answer = self.server.ask("session/set_config_option", params).await;
        let answer = answer.map_err(|error| self.failed(error))?;
        lock(&self.conversation)
            .offer
            .update(&answer["configOptions"]);
        Ok(())
    }

    /// Makes every option what it was, after a change that worked only in part.
    async fn restore(&self, before: &State) -> Result<(), ProviderError> {
        let own = |value: &Option<String>| value.clone().map(Value::from);
        let now = self.look(Conversation::state);
        let mut all = vec![
            (What::Model, own(&before.model), own(&now.model)),
            (What::Mode, own(&before.mode), own(&now.mode)),
            (What::Thinking, own(&before.thinking), own(&now.thinking)),
        ];
        for (name, value) in &before.options {
            let now = now.options.get(name).cloned();
            all.push((What::Other(name.clone()), Some(value.clone()), now));
        }
        for (what, before, now) in all {
            if let Some(value) = before.filter(|before| now.as_ref() != Some(before)) {
                self.choose(Choice { what, value }).await?;
            }
        }
        Ok(())
    }

    /// Follows the helpers of the agent from now on. `folder` is where the program writes down what
    /// they do.
    pub async fn follow(&self, folder: PathBuf, cwd: String) {
        let known = |conversation: &Conversation| {
            let session = conversation.session().to_owned();
            (session, conversation.tools())
        };
        let (session, tools) = self.look(known);
        let known = move || {
            // It reads the files of all earlier helpers, which the daemon knows already.
            let mut subagents = Subagents::new(folder, &session, &cwd, tools, Instant::now())?;
            subagents.take();
            Some(subagents)
        };
        match tokio::task::spawn_blocking(known).await {
            Ok(subagents) => {
                let follow = |conversation: &mut Conversation| conversation.follow(subagents);
                self.with(follow).await;
            }
            Err(error) => tracing::error!(%error, "the helpers of Antigravity are not followed"),
        }
    }

    pub async fn tell_state(&self) {
        self.with(Conversation::tell_state).await;
    }

    pub async fn wait_for_commands(&self) {
        let mut heard = self.heard.subscribe();
        let known = async {
            // `self` keeps the sender, so waiting for a change cannot fail.
            while self.look(|conversation| conversation.commands.is_none())
                && lock(&self.over).is_none()
                && heard.changed().await.is_ok()
            {}
        };
        drop(tokio::time::timeout(COMMANDS_LIMIT, known).await);
    }

    /// Why the program did not do something. If it is gone, this says how it ended.
    fn failed(&self, refusal: Refusal) -> ProviderError {
        let over = lock(&self.over).clone();
        match (refusal, over) {
            (Refusal::Ended, Some(why)) => ProviderError(why),
            (refusal, _) => refused(refusal),
        }
    }

    fn check_open(&self) -> Result<(), ProviderError> {
        match lock(&self.over).clone() {
            Some(why) => Err(ProviderError(why)),
            None => Ok(()),
        }
    }

    /// Gives the agent its answers and messages, and the daemon its events.
    async fn pass_on(&self, happened: Happened) {
        for (id, answer) in happened.answers {
            self.server.answer(&id, Ok(answer));
        }
        if let Some((number, prompt)) = happened.next {
            let sent = self.server.ask_in_order(number, "session/prompt", &prompt);
            if let Err(error) = sent {
                tracing::debug!(%error, "Antigravity ended before it got a message");
            }
        }
        let Some(events) = self.events.upgrade() else {
            return;
        };
        for event in happened.events {
            if events.send(event).await.is_err() {
                return;
            }
        }
    }

    /// Lets the conversation change, and passes on what follows from it.
    async fn with<T>(&self, change: impl FnOnce(&mut Conversation) -> T) -> T {
        let (result, happened) = {
            let mut conversation = lock(&self.conversation);
            let result = change(&mut conversation);
            (result, conversation.take())
        };
        self.wake.notify_one();
        self.pass_on(happened).await;
        result
    }

    fn take_in(&self, message: Incoming) {
        let now = Instant::now();
        match message {
            // The daemon is ending the program, and nobody waits for what it still says.
            Incoming::Request { .. } | Incoming::Notice { .. } if lock(&self.over).is_some() => {}
            Incoming::Request { id, method, params } if method == "session/request_permission" => {
                lock(&self.conversation).ask(id, &params, now);
            }
            Incoming::Request { id, method, params } if method == "elicitation/create" => {
                lock(&self.conversation).ask_form(id, &params, now);
            }
            Incoming::Request { id, method, .. } => {
                self.server.answer(&id, not_offered(method));
            }
            Incoming::Notice { method, params } if method == "session/update" => {
                lock(&self.conversation).update(&params, now);
            }
            Incoming::Notice { method, .. } => {
                tracing::debug!(method, "Antigravity said something unknown");
            }
            Incoming::Finished {
                number,
                answer,
                details,
            } => {
                let opening = lock(&self.opening).take_if(|(waiting, _)| *waiting == number);
                let mut conversation = lock(&self.conversation);
                match opening {
                    Some((_, opening)) => {
                        let opened =
                            answer.map(|answer| conversation.opened(&answer, self.repeats_first));
                        drop(opening.send(opened));
                    }
                    None => conversation.finished(number, answer, details, now),
                }
            }
            Incoming::Ended(end) => {
                let why = ended(&end);
                // It was already over if the daemon ended the program itself.
                let mut over = lock(&self.over);
                if over.is_none() {
                    tracing::warn!(why, words = end.words, "Antigravity ended by itself");
                    *over = Some(why.clone());
                }
                drop(over);
                lock(&self.opening).take();
                lock(&self.conversation).lost(&why);
            }
        }
    }

    /// Ends the program, because only that surely ends the turn. The next message opens the
    /// conversation again.
    async fn stop_program(&self, turn: &str) {
        *lock(&self.over) = Some("ACP session is closed".into());
        let happened = {
            let mut conversation = lock(&self.conversation);
            // Before the program's end is known, which would look like a failure.
            conversation.stopped(turn);
            conversation.take()
        };
        // Before the program ends, because the events end with it.
        self.pass_on(happened).await;
        self.server.close().await;
        self.heard.send_replace(());
    }
}

/// Takes over what the program says until it ends or nobody needs the conversation any more.
async fn listen(
    talk: Weak<Talk>,
    mut incoming: mpsc::UnboundedReceiver<Incoming>,
    wake: Arc<Notify>,
    // The events end with this function.
    _events: mpsc::Sender<Event>,
) {
    loop {
        let next = talk.upgrade().and_then(|talk| {
            talk.look(|conversation| {
                let times = [conversation.settle_at(), conversation.work_at()];
                times.into_iter().flatten().min()
            })
        });
        let in_time = async {
            match next {
                Some(at) => tokio::time::sleep_until(at.into()).await,
                None => std::future::pending().await,
            }
        };
        // What the program said before comes before the end of the turn.
        let message = tokio::select! {
            biased;
            message = incoming.recv() => match message {
                Some(message) => Some(message),
                None => return,
            },
            () = in_time => None,
            () = wake.notified() => continue,
        };
        let Some(talk) = talk.upgrade() else {
            return;
        };
        let is_over = matches!(message, Some(Incoming::Ended(_)));
        match message {
            Some(message) => talk.take_in(message),
            None => {
                let mut conversation = lock(&talk.conversation);
                conversation.work(Instant::now());
                conversation.settle(Instant::now());
            }
        }
        let happened = lock(&talk.conversation).take();
        talk.pass_on(happened).await;
        talk.heard.send_replace(());
        if is_over {
            return;
        }
    }
}

impl Handle for Talk {
    fn prompt<'a>(
        &'a self,
        turn: &'a str,
        prompt: &'a Prompt,
    ) -> BoxFuture<'a, Result<(), ProviderError>> {
        Box::pin(async move {
            self.check_open()?;
            let number = self.server.next_number();
            self.with(|conversation| conversation.begin(turn, number, prompt))
                .await;
            let params = self.message(prompt);
            let sent = self.server.ask_in_order(number, "session/prompt", &params);
            sent.map_err(|error| {
                lock(&self.conversation).abandon();
                self.failed(error)
            })
        })
    }

    fn can_steer(&self) -> bool {
        true
    }

    fn steer<'a>(
        &'a self,
        turn: &'a str,
        prompt: &'a Prompt,
    ) -> BoxFuture<'a, Result<bool, ProviderError>> {
        Box::pin(async move {
            let params = self.message(prompt);
            let number = self.server.next_number();
            let add = |conversation: &mut Conversation| {
                let takes = conversation.takes_more(turn);
                if takes {
                    conversation.add(number, params, Instant::now());
                    conversation.name(prompt);
                }
                takes
            };
            Ok(self.with(add).await)
        })
    }

    fn interrupt<'a>(&'a self, turn: &'a str) -> BoxFuture<'a, Result<(), ProviderError>> {
        Box::pin(async move {
            let mut heard = self.heard.subscribe();
            let runs = || self.look(|conversation| conversation.turn() == Some(turn));
            if !runs() {
                return Ok(());
            }
            let session = self.look(|conversation| conversation.session().to_owned());
            let only_tools = self.with(Conversation::stop).await;
            let told = self
                .server
                .tell("session/cancel", &json!({ "sessionId": session }));
            if let Err(error) = told {
                tracing::debug!(%error, "Antigravity ended before it could stop");
            }
            if !only_tools {
                let over = async {
                    // `self` keeps the sender, so waiting for a change cannot fail.
                    while runs() && heard.changed().await.is_ok() {}
                };
                drop(tokio::time::timeout(STOP_LIMIT, over).await);
            }
            if runs() {
                self.stop_program(turn).await;
            }
            Ok(())
        })
    }

    fn answer<'a>(
        &'a self,
        request: &'a str,
        answer: &'a Answer,
    ) -> BoxFuture<'a, Result<Option<Prompt>, ProviderError>> {
        Box::pin(async move {
            let answer = |talk: &mut Conversation| talk.answer(request, answer, Instant::now());
            self.with(answer).await.map(|()| None)
        })
    }

    fn change<'a>(&'a self, change: &'a Change) -> BoxFuture<'a, Result<Changed, ProviderError>> {
        Box::pin(async move {
            self.check_open()?;
            let own = |value: &Option<String>| Value::from(value.clone());
            let choices = match change {
                Change::Mode(mode) => vec![(What::Mode, mode.as_str().into())],
                Change::Model(model) => vec![(What::Model, own(model))],
                Change::Thinking(level) => vec![(What::Thinking, own(level))],
                Change::Options(new) => {
                    let new = new.iter();
                    let new = new.map(|(name, value)| (What::Other(name.clone()), value.clone()));
                    new.collect()
                }
            };
            let choices = choices.into_iter();
            let choices = choices.map(|(what, value)| Choice { what, value });
            let before = self.look(Conversation::state);
            if let Change::Mode(mode) = change
                && (mode == FULL_ACCESS) != (before.mode.as_deref() == Some(FULL_ACCESS))
                && self.look(Conversation::is_busy)
            {
                return Err(ProviderError(
                    "Finish or stop the current turn before switching to or from Full access."
                        .into(),
                ));
            }
            for choice in self.in_order(choices.collect()) {
                if let Err(error) = self.choose(choice).await {
                    if let Err(again) = self.restore(&before).await {
                        tracing::warn!(%again, "Antigravity did not take back a change");
                    }
                    return Err(error);
                }
            }
            let now = self.look(Conversation::state);
            Ok(Changed {
                besides: besides(change, &before, &now),
                settings: now.settings,
                ..Changed::default()
            })
        })
    }

    fn commands(&self) -> BoxFuture<'_, Result<Option<Vec<Command>>, ProviderError>> {
        Box::pin(async {
            let known = self.look(|conversation| conversation.commands.clone());
            Ok(Some(known.unwrap_or_default()))
        })
    }

    fn can_stop(&self) -> BoxFuture<'_, Result<bool, ProviderError>> {
        let is_busy = self.look(Conversation::is_busy);
        Box::pin(async move { Ok(!is_busy) })
    }

    fn is_over(&self) -> bool {
        lock(&self.over).is_some() || self.server.has_ended()
    }

    fn close(&self) -> BoxFuture<'_, ()> {
        Box::pin(async {
            let was_over = lock(&self.over)
                .replace("ACP session is closed".into())
                .is_some();
            let leave = |conversation: &mut Conversation| {
                conversation.cancel_requests(None);
                conversation.leave_subagents();
            };
            self.with(leave).await;
            let session = self.look(|conversation| conversation.session().to_owned());
            if !was_over && !session.is_empty() {
                let about = json!({ "sessionId": session });
                let closed = self.server.ask_within(CLOSE_LIMIT, "session/close", about);
                if let Err(error) = closed.await {
                    tracing::debug!(%error, "Antigravity did not close its conversation");
                }
            }
            self.server.close().await;
        })
    }
}

impl Talk {
    fn message(&self, prompt: &Prompt) -> Value {
        let session = self.look(|conversation| conversation.session().to_owned());
        let blocks: Vec<_> = prompt.blocks.iter().map(block).collect();
        json!({ "sessionId": session, "prompt": blocks })
    }
}

/// What the agent made of a change, where that is something else than the user asked for.
fn besides(change: &Change, before: &State, now: &State) -> Vec<Change> {
    let mut besides = vec![];
    let mode = match change {
        Change::Mode(mode) => Some(mode),
        _ => before.mode.as_ref(),
    };
    if let Some(now) = now.mode.as_ref().filter(|now| Some(*now) != mode) {
        besides.push(Change::Mode(now.clone()));
    }
    let model = match change {
        Change::Model(model) => model,
        _ => &before.model,
    };
    if *model != now.model {
        besides.push(Change::Model(now.model.clone()));
    }
    // Also if it stayed the same, because nobody may have chosen it so far.
    if *change != Change::Thinking(now.thinking.clone()) {
        besides.push(Change::Thinking(now.thinking.clone()));
    }
    let empty = Map::new();
    let asked = match change {
        Change::Options(new) => new,
        _ => &empty,
    };
    let known = |name: &String| asked.get(name).or_else(|| before.options.get(name));
    let others = now.options.iter();
    let others = others.filter(|(name, value)| known(name) != Some(*value));
    let others: Map<_, _> = others
        .map(|(name, value)| (name.clone(), value.clone()))
        .collect();
    if !others.is_empty() {
        besides.push(Change::Options(others));
    }
    besides
}
