//! An open conversation, and what the daemon asks of it. What OpenCode says about it is read by
//! [`super::follower`].

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Mutex;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use hyper::Method;
use indexmap::IndexMap;
use paseo_core::agents::{
    Answer, Change, Outcome, Prompt, Request, RequestKind, Saved, Usage, patch,
};
use paseo_core::timeline::Item;
use serde_json::{Map, Value, json};
use tokio::sync::{Notify, mpsc, watch};

use super::super::child::lock;
use super::background::Shells;
use super::catalog::{self, USUAL};
use super::history;
use super::http::{Api, Failure};
use super::images;
use super::link::Binding;
use super::options::{self, AUTO_ACCEPT};
use super::prompt::{Prepared, prepare};
use super::requests::{Reply, Requests, dropped};
use super::timeline::{CLIENT_ID, FORM, Step};
use super::wire::{Answer as Data, End, Form, Kind, ModelRef, Permission, Problem, Session};
use crate::providers::{Changed, Event, ProviderError, Rewound, What, refuse_fixed_options};

/// How long a stopped turn may go on.
const REST_LIMIT: Duration = Duration::from_secs(30);
/// How many tool calls and answers are remembered with their turns.
const REMEMBERED: usize = 1000;

pub struct Talk {
    pub api: Api,
    pub id: String,
    pub cwd: String,
    /// The daemon's own folder.
    pub home: PathBuf,
    /// The conversation as Paseo's plugin knows it.
    pub binding: Binding,
    pub state: Mutex<State>,
    /// The commands in the background.
    pub shells: Shells,
    /// The turn has to be looked at.
    pub nudge: Notify,
    /// Something about the turn is not as before.
    turned: watch::Sender<()>,
}

pub struct State {
    /// `None` when the conversation is over. Everything is sent with the lock held, so that it
    /// arrives in the order in which it happened.
    out: Option<mpsc::UnboundedSender<Event>>,
    pub session: Session,
    /// How to go back to the conversation.
    pub saved: Saved,
    /// How often the mode and the model were changed here. What was read before that is old.
    pub choices: u64,
    /// The way of thinking that the user chose. It stays when the next model has it, too.
    thinking: Option<String>,
    options: Map<String, Value>,
    pub turn: Option<Turn>,
    /// Changes with everything that decides whether a turn is over.
    pub revision: u64,
    /// How the turn ended, as an event said.
    pub ending: Option<Ending>,
    pub requests: Requests,
    /// The conversation was opened. What its helpers did before that is not told, because the
    /// daemon knows it.
    pub is_open: bool,
    /// The messages behind the names that OpenCode keeps for us.
    sent: HashMap<String, Vec<String>>,
    /// The turns in which these began. They end there, too.
    turns: IndexMap<String, String>,
}

#[derive(Debug, Clone)]
pub struct Turn {
    pub id: String,
    /// OpenCode has the message.
    pub accepted: bool,
    /// The end of the turn before, in OpenCode's words.
    pub idle_before: Option<u64>,
    /// The answer must have a form.
    pub form: bool,
    /// When it began here.
    pub began: u64,
    /// The user denied a request, which stops the turn.
    pub denied: bool,
    pub interrupted: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Ending {
    Succeeded,
    Failed(Problem),
    Interrupted,
}

impl State {
    pub fn new(
        out: mpsc::UnboundedSender<Event>,
        session: Session,
        thinking: Option<String>,
        options: Map<String, Value>,
        saved: Saved,
    ) -> Self {
        Self {
            out: Some(out),
            session,
            saved,
            choices: 0,
            thinking,
            options,
            turn: None,
            revision: 0,
            ending: None,
            requests: Requests::default(),
            is_open: false,
            sent: HashMap::new(),
            turns: IndexMap::new(),
        }
    }

    /// Nothing more is told.
    pub fn is_over(&self) -> bool {
        self.out.is_none()
    }

    fn turn_id(&self) -> String {
        self.turn
            .as_ref()
            .map(|turn| turn.id.clone())
            .unwrap_or_default()
    }

    pub fn tell(&self, what: What) {
        self.tell_in(self.turn_id(), what);
    }

    fn tell_in(&self, turn: String, what: What) {
        if let Some(out) = &self.out {
            // It fails if nobody needs the conversation any more.
            let _ = out.send(Event { turn, what });
        }
    }

    /// Shows a row in the turn that it belongs to.
    pub fn show(&mut self, item: Item) {
        let key = match &item {
            Item::UserMessage {
                message_id: Some(name),
                client_message_id: Some(own),
                text,
                ..
            } => {
                if let Some(messages) = self.sent.get(own) {
                    let messages = messages.clone();
                    let (name, text) = (name.clone(), text.clone());
                    let named = What::Named {
                        messages,
                        name,
                        text,
                    };
                    return self.tell(named);
                }
                None
            }
            Item::ToolCall(call) => Some(format!("tool:{}", call.call_id)),
            Item::AssistantMessage { message_id, .. } => {
                message_id.as_ref().map(|id| format!("message:{id}"))
            }
            _ => None,
        };
        let current = self.turn_id();
        let turn = match key {
            Some(key) => match self.turns.get(&key) {
                Some(turn) => turn.clone(),
                None => {
                    if !current.is_empty() {
                        self.turns.insert(key, current.clone());
                        if self.turns.len() > REMEMBERED {
                            self.turns.shift_remove_index(0);
                        }
                    }
                    current
                }
            },
            None => current,
        };
        self.tell_in(turn, What::Item(item));
    }

    pub fn accepts_all(&self) -> bool {
        options::accepts_all(&self.options)
    }

    pub fn usage(&self) -> Usage {
        let Session { tokens, cost, .. } = &self.session;
        Usage {
            input_tokens: Some(tokens.input),
            cached_input_tokens: Some(tokens.cache.read),
            output_tokens: Some(tokens.output),
            total_cost_usd: Some(*cost),
            context_window_max_tokens: None,
            context_window_used_tokens: None,
        }
    }

    /// Takes over what OpenCode says about the conversation. `choices` is from before the question.
    pub fn renew(&mut self, session: Session, choices: u64) {
        if choices != self.choices {
            return;
        }
        let before = std::mem::replace(&mut self.session, session);
        if let Some(mode) = self.session.agent.clone()
            && before.agent.as_ref() != Some(&mode)
        {
            self.choices += 1;
            self.tell(What::Mode(mode));
        }
        let name = |session: &Session| session.model.as_ref().map(ModelRef::name);
        if let Some(id) = name(&self.session)
            && name(&before).as_ref() != Some(&id)
        {
            let settings = options::settings();
            self.tell(What::Model { id, settings });
        }
    }
}

/// Now, as OpenCode counts it.
fn milliseconds() -> u64 {
    let since = SystemTime::now().duration_since(UNIX_EPOCH);
    since.map_or(0, |since| {
        u64::try_from(since.as_millis()).unwrap_or(u64::MAX)
    })
}

impl Talk {
    pub fn new(api: Api, cwd: String, home: PathBuf, binding: Binding, state: State) -> Self {
        Self {
            api,
            id: state.session.id.clone(),
            cwd,
            home,
            binding,
            state: Mutex::new(state),
            shells: Shells::default(),
            nudge: Notify::new(),
            turned: watch::Sender::new(()),
        }
    }

    pub fn path(&self, what: &str) -> String {
        format!("/api/session/{}{what}", self.id)
    }

    pub async fn read_session(&self) -> Result<Session, Failure> {
        let answer: Data<Session> = self.api.get(&self.path(""), &[]).await?;
        Ok(answer.data)
    }

    /// The row for something new. A picture is saved first.
    pub async fn row(&self, step: Step) -> Item {
        match step {
            Step::Row(item) => item,
            Step::Picture(picture) => {
                let (uri, mime) = (&picture.uri, &picture.mime);
                images::shown(&self.home, uri, mime, &picture.call, picture.index).await
            }
        }
    }

    async fn ask(&self, what: &str, body: &Value) -> Result<(), Failure> {
        self.api.tell(Method::POST, &self.path(what), body).await
    }

    fn turn_changed(&self) {
        self.turned.send_replace(());
        self.nudge.notify_one();
    }

    /// OpenCode works although nobody asked for it, as after a command in the background.
    pub fn adopt_turn(&self) {
        let mut state = lock(&self.state);
        if state.turn.is_some() {
            return;
        }
        let id = uuid::Uuid::new_v4().to_string();
        state.turn = Some(Turn {
            id,
            accepted: true,
            idle_before: state.session.time.idle,
            form: false,
            began: 0,
            denied: false,
            interrupted: false,
        });
        state.ending = None;
        state.revision += 1;
        state.tell(What::Began);
    }

    /// `false` if the turn is over already.
    pub fn end_turn(&self, turn: &str, outcome: Outcome) -> bool {
        let mut state = lock(&self.state);
        if state.turn.as_ref().is_none_or(|now| now.id != turn) {
            return false;
        }
        state.tell(What::Ended(outcome));
        state.turn = None;
        state.revision += 1;
        drop(state);
        self.turned.send_replace(());
        true
    }

    /// Nothing more is told.
    pub fn end(&self) {
        lock(&self.state).out = None;
    }

    /// The server is gone. The daemon opens the conversation again with the next message.
    pub fn lose(&self, why: String) {
        let turn = lock(&self.state).turn.as_ref().map(|turn| turn.id.clone());
        if let Some(turn) = turn {
            let failed = Outcome::Failed {
                error: why,
                code: None,
                details: None,
            };
            self.end_turn(&turn, failed);
        }
        let mut state = lock(&self.state);
        state.tell(What::Background(None));
        state.out = None;
        self.shells.lose_sight();
    }

    pub async fn start(&self, turn: &str, prompt: &Prompt) -> Result<(), ProviderError> {
        let is_schema = |form: &Value| form.is_object() || form.is_boolean();
        if !prompt.form.as_ref().is_none_or(is_schema) {
            let why = "The form of the answer has to be a JSON schema";
            return Err(ProviderError(why.into()));
        }
        {
            let mut state = lock(&self.state);
            if state.out.is_none() {
                return Err(ProviderError("OpenCode helper server exited".into()));
            }
            if state.turn.is_some() {
                let why = "OpenCode session already has an active turn";
                return Err(ProviderError(why.into()));
            }
            state.turn = Some(Turn {
                id: turn.into(),
                accepted: false,
                idle_before: state.session.time.idle,
                form: prompt.form.is_some(),
                began: milliseconds(),
                denied: false,
                interrupted: false,
            });
            state.ending = None;
            state.revision += 1;
        }
        // Whoever asked may give up in the middle.
        let undo = Undo { talk: self, turn };
        self.binding.renew().await?;
        // Somebody may have worked in this conversation outside of the daemon since the last look.
        let choices = lock(&self.state).choices;
        if let Ok(session) = self.read_session().await {
            let mut state = lock(&self.state);
            let idle = session.time.idle;
            state.renew(session, choices);
            if let Some(now) = state.turn.as_mut().filter(|now| now.id == turn) {
                now.idle_before = idle;
            }
        }
        self.give(prompt).await?;
        std::mem::forget(undo);
        let mut state = lock(&self.state);
        match &mut state.turn {
            Some(now) if now.id == turn => now.accepted = true,
            _ => return Err(ProviderError("OpenCode helper server exited".into())),
        }
        state.revision += 1;
        drop(state);
        // It can be over before the answer to the request arrives.
        self.turn_changed();
        Ok(())
    }

    async fn give(&self, prompt: &Prompt) -> Result<(), ProviderError> {
        match self.prepare(prompt).await? {
            Prepared::Compact => self.ask("/compact", &json!({})).await?,
            Prepared::Command { name, content } => {
                let mut body = json!({ "name": name });
                content.add_to(&mut body);
                self.ask("/command", &body).await?;
            }
            Prepared::Prompt(content) => {
                let mut body = json!({ "metadata": self.name(prompt) });
                if let Some(form) = &prompt.form {
                    body["metadata"][FORM] = form.clone();
                }
                content.add_to(&mut body);
                self.ask("/prompt", &body).await?;
            }
        }
        Ok(())
    }

    async fn prepare(&self, prompt: &Prompt) -> Result<Prepared, ProviderError> {
        prepare(prompt, async || {
            catalog::commands(&self.api, &self.cwd).await
        })
        .await
    }

    /// What OpenCode keeps with a message, so that the message is known again later.
    fn name(&self, prompt: &Prompt) -> Value {
        let Some(own) = prompt.ids.last() else {
            return json!({});
        };
        let mut state = lock(&self.state);
        state.sent.insert(own.clone(), prompt.ids.clone());
        json!({ CLIENT_ID: own })
    }

    /// `false` if the turn is over, or if the message needs a turn of its own.
    pub async fn steer(&self, turn: &str, prompt: &Prompt) -> Result<bool, ProviderError> {
        let runs = || {
            let state = lock(&self.state);
            let now = state.turn.as_ref();
            now.is_some_and(|now| now.id == turn && !now.interrupted)
        };
        if !runs() {
            return Ok(false);
        }
        let Prepared::Prompt(content) = self.prepare(prompt).await? else {
            return Ok(false);
        };
        if !runs() {
            return Ok(false);
        }
        let mut body = json!({ "delivery": "steer", "metadata": self.name(prompt) });
        content.add_to(&mut body);
        self.ask("/prompt", &body).await?;
        // The message counts as the answer to whatever the agent waits for.
        for request in self.waiting(|_| true) {
            let why = "The user answered with a message instead of approving. Their message \
                       follows.";
            self.answer(&request, &Answer::too_late(why)).await?;
        }
        Ok(true)
    }

    fn waiting(&self, which: impl Fn(&Request) -> bool) -> Vec<String> {
        let state = lock(&self.state);
        let all = state.requests.all().filter(|request| which(request));
        all.map(|request| request.id.clone()).collect()
    }

    pub async fn interrupt(&self, turn: &str) -> Result<(), ProviderError> {
        // OpenCode would have nothing to stop before it has the message.
        let mut turned = self.turned.subscribe();
        loop {
            {
                let state = lock(&self.state);
                match &state.turn {
                    Some(now) if now.id == turn && !now.accepted => {}
                    Some(now) if now.id == turn => break,
                    _ => return Ok(()),
                }
            }
            if turned.changed().await.is_err() {
                return Ok(());
            }
        }
        self.ask("/interrupt", &json!({})).await?;
        {
            let mut state = lock(&self.state);
            if let Some(now) = state.turn.as_mut().filter(|now| now.id == turn) {
                now.interrupted = true;
                state.revision += 1;
            }
        }
        self.turn_changed();
        Ok(())
    }

    pub async fn answer(&self, id: &str, answer: &Answer) -> Result<(), ProviderError> {
        let reply = lock(&self.state).requests.answer(id, answer)?;
        // Whoever asked may give up in the middle.
        let reopen = Reopen { talk: self, id };
        let owner = lock(&self.state).requests.owner(id).map(str::to_owned);
        let owner = owner.as_deref().unwrap_or(&self.id);
        let form = format!("/api/session/{owner}/form/{id}");
        let sent = match reply {
            Reply::Permission(body) => {
                let path = format!("/api/session/{owner}/permission/{id}/reply");
                self.api.tell(Method::POST, &path, &body).await
            }
            Reply::Form(body) => {
                let path = format!("{form}/reply");
                self.api.tell(Method::POST, &path, &body).await
            }
            Reply::Dismiss => self.api.delete(&form, &[]).await,
        };
        let answer = match sent {
            Ok(()) => answer.clone(),
            Err(failure) if failure.is_missing() => dropped(),
            Err(failure) => return Err(failure.into()),
        };
        std::mem::forget(reopen);
        self.settle(id, answer);
        Ok(())
    }

    /// Asks the user what a conversation asks now, and takes back what it no longer asks.
    pub async fn compare_requests(&self, session: &str) -> Result<(), Failure> {
        let path = |what: &str| format!("/api/session/{session}/{what}");
        let (permissions, forms) = (path("permission"), path("form"));
        let (permissions, forms) = tokio::try_join!(
            self.api.get::<Data<Vec<Permission>>>(&permissions, &[]),
            self.api.get::<Data<Vec<Form>>>(&forms, &[]),
        )?;
        self.take_requests(session, permissions.data, forms.data)
            .await;
        Ok(())
    }

    pub async fn take_requests(
        &self,
        session: &str,
        permissions: Vec<Permission>,
        forms: Vec<Form>,
    ) {
        let mut agreed = vec![];
        {
            let mut state = lock(&self.state);
            let (new, gone) =
                state
                    .requests
                    .compare(session, permissions, forms, &self.binding.tools);
            for request in gone {
                let answer = dropped();
                state.tell(What::Answered { request, answer });
            }
            for request in new {
                if request.kind == RequestKind::Tool && state.accepts_all() {
                    agreed.push(request);
                } else {
                    state.tell(What::Asked(Box::new(request)));
                }
            }
        }
        for request in agreed {
            if let Err(error) = self.answer(&request.id, &yes()).await {
                tracing::warn!(%error, "OpenCode did not take a permission, so the user is asked");
                lock(&self.state).tell(What::Asked(Box::new(request)));
            }
        }
    }

    /// The answer to a request took effect.
    fn settle(&self, id: &str, answer: Answer) {
        let mut state = lock(&self.state);
        let own = state.requests.owner(id) == Some(&self.id);
        if !state.requests.settle(id) {
            return;
        }
        let denied = own && matches!(answer, Answer::Deny { .. });
        state.tell(What::Answered {
            request: id.into(),
            answer,
        });
        // OpenCode ends the turn then, and calls it a shutdown.
        if denied && let Some(turn) = &mut state.turn {
            turn.denied = true;
            state.revision += 1;
            drop(state);
            self.turn_changed();
        }
    }

    pub async fn change(&self, change: &Change) -> Result<Changed, ProviderError> {
        let mut besides = vec![];
        match change {
            Change::Mode(mode) => {
                self.ask("/agent", &json!({ "agent": mode })).await?;
                let mut state = lock(&self.state);
                state.session.agent = Some(mode.clone());
                state.choices += 1;
            }
            Change::Model(model) => besides = self.choose_model(model.as_deref()).await?,
            Change::Thinking(level) => {
                let model = lock(&self.state).session.model.clone();
                let model = model.ok_or_else(no_model)?;
                let next = catalog::model_ref(&model.name(), level.as_deref())?;
                self.switch(&next).await?;
                lock(&self.state).thinking.clone_from(&next.variant);
                besides.push(Change::Thinking(next.variant));
            }
            Change::Options(new) => self.change_options(new).await?,
        }
        Ok(Changed {
            besides,
            settings: options::settings(),
            ..Changed::default()
        })
    }

    async fn switch(&self, model: &ModelRef) -> Result<(), ProviderError> {
        self.ask("/model", &json!({ "model": model })).await?;
        let mut state = lock(&self.state);
        state.session.model = Some(model.clone());
        state.choices += 1;
        Ok(())
    }

    /// Returns what else changed.
    async fn choose_model(&self, model: Option<&str>) -> Result<Vec<Change>, ProviderError> {
        let wanted = match model {
            Some(model) => catalog::model_ref(model, None)?,
            None => {
                let usual = catalog::usual_model(&self.api, &self.cwd).await?;
                let usual =
                    usual.ok_or_else(|| ProviderError("OpenCode has no default model".into()))?;
                ModelRef {
                    id: usual.id,
                    provider: usual.provider,
                    variant: None,
                }
            }
        };
        let models = catalog::models(&self.api, &self.cwd).await?;
        let found = models.iter().find(|model| {
            model.enabled && model.provider == wanted.provider && model.id == wanted.id
        });
        let found = found.ok_or_else(|| {
            ProviderError(format!("OpenCode model unavailable: {}", wanted.name()))
        })?;
        let variant = lock(&self.state).thinking.clone();
        let variant = variant.filter(|variant| {
            variant != USUAL && found.variants.iter().any(|known| known.id == *variant)
        });
        let next = ModelRef { variant, ..wanted };
        self.switch(&next).await?;
        lock(&self.state).thinking.clone_from(&next.variant);
        let mut besides = vec![Change::Thinking(next.variant.clone())];
        if model.is_none() {
            besides.push(Change::Model(Some(next.name())));
        }
        Ok(besides)
    }

    /// Only one of the options counts for an open conversation.
    async fn change_options(&self, new: &Map<String, Value>) -> Result<(), ProviderError> {
        let before = lock(&self.state).options.clone();
        let changed = new.iter().filter(|(name, value)| {
            let old = before.get(*name).unwrap_or(&Value::Null);
            *name != AUTO_ACCEPT && old != *value
        });
        refuse_fixed_options(super::ID, changed.map(|(name, _)| name))?;
        let mut next = before.clone();
        patch(&mut next, new);
        options::check(&next)?;
        lock(&self.state).options = next.clone();
        if options::accepts_all(&next) {
            self.accept_all(before).await?;
        }
        let mut state = lock(&self.state);
        let metadata = &mut state.saved.metadata;
        metadata.insert("providerOptions".into(), next.into());
        state.tell(What::Saved(state.saved.clone()));
        Ok(())
    }

    /// Answers everything that waits, except for questions. The options were `before`.
    async fn accept_all(&self, before: Map<String, Value>) -> Result<(), ProviderError> {
        for request in self.waiting(|request| request.kind != RequestKind::Question) {
            if let Err(error) = self.answer(&request, &yes()).await {
                // The agent goes on asking as before.
                lock(&self.state).options = before;
                return Err(error);
            }
        }
        Ok(())
    }

    /// Stops whatever goes on. OpenCode refuses to go back while it works.
    async fn rest(&self) -> Result<(), ProviderError> {
        let mut turned = self.turned.subscribe();
        let turn = lock(&self.state).turn.as_ref().map(|turn| turn.id.clone());
        let Some(turn) = turn else {
            return Ok(self.ask("/interrupt", &json!({})).await?);
        };
        self.interrupt(&turn).await?;
        let over = || {
            let state = lock(&self.state);
            state.turn.as_ref().is_none_or(|now| now.id != turn)
        };
        let ended = async { while !over() && turned.changed().await.is_ok() {} };
        let ended = tokio::time::timeout(REST_LIMIT, ended).await;
        ended.map_err(|_| ProviderError("OpenCode did not stop in time".into()))
    }

    /// Goes back to before a message.
    pub async fn rewind(&self, message: &str, files: bool) -> Result<Rewound, ProviderError> {
        self.rest().await?;
        let body = json!({ "messageID": message, "files": files });
        let staged = async {
            self.ask("/revert/stage", &body).await?;
            self.ask("/revert/commit", &json!({})).await
        };
        // Something can have changed even if OpenCode refused.
        if let Err(failure) = staged.await {
            tracing::warn!(%failure, "it is not clear whether OpenCode went back");
            return Ok(Rewound::default());
        }
        Ok(Rewound {
            cut: Some(paseo_core::timeline::Cut::AtTarget),
            saved: None,
        })
    }

    pub async fn messages(&self) -> Result<Vec<String>, ProviderError> {
        let all = history::all(&self.api, &self.id).await?;
        let own = all.into_iter();
        let own = own.filter(|message| matches!(message.kind, Kind::User { .. }));
        Ok(own.map(|message| message.id).collect())
    }

    /// Whether the last turn ended after `turn` began, in OpenCode's words.
    pub fn is_over(session: &Session, turn: &Turn) -> Option<End> {
        let (outcome, idle) = (session.outcome?, session.time.idle?);
        let old = turn.idle_before.is_some_and(|before| idle <= before);
        let busy = session.time.busy.is_some_and(|busy| idle < busy);
        (!old && !busy).then_some(outcome)
    }
}

pub fn yes() -> Answer {
    Answer::Allow {
        selected_action_id: None,
        updated_input: None,
        updated_permissions: None,
    }
}

pub fn no_model() -> ProviderError {
    ProviderError("Select an OpenCode model before changing its variant".into())
}

/// Forgets a turn that OpenCode did not take.
struct Undo<'a> {
    talk: &'a Talk,
    turn: &'a str,
}

impl Drop for Undo<'_> {
    fn drop(&mut self) {
        let mut state = lock(&self.talk.state);
        if state.turn.as_ref().is_some_and(|now| now.id == self.turn) {
            state.turn = None;
            state.revision += 1;
        }
        drop(state);
        self.talk.turned.send_replace(());
    }
}

/// The answer to a request did not arrive.
struct Reopen<'a> {
    talk: &'a Talk,
    id: &'a str,
}

impl Drop for Reopen<'_> {
    fn drop(&mut self) {
        lock(&self.talk.state).requests.reopen(self.id);
    }
}
