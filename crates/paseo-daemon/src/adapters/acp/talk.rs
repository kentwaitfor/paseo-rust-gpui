//! An open conversation with an agent: passes messages between its program and the daemon.

use std::path::Path;
use std::sync::{Arc, Mutex, Weak};
use std::time::{Duration, Instant};

use futures_util::future::BoxFuture;
use paseo_core::agents::{Answer, Block, Change, Command, Outcome, Prompt, Saved, written};
use paseo_core::timeline::Item;
use serde_json::{Map, Value, json};
use tokio::sync::{mpsc, oneshot, watch};
use uuid::Uuid;

use super::commands::Runner;
use super::conversation::{Conversation, Happened};
use super::offer::{MODE, MODEL, THINKING, names};
use super::server::{INVALID_PARAMS, Incoming, Refused, Server, disconnected, failed};
use super::{ACCEPT, Can, ID, check, settings};
use crate::adapters::child::{Refusal, lock};
use crate::providers::{Changed, Event, Handle, ProviderError, What, refuse_fixed_options};

/// How long the agent may take to stop a turn before it is ended by force.
const STOP_LIMIT: Duration = Duration::from_secs(10);
/// How long the agent may take to close a conversation.
const CLOSE_LIMIT: Duration = Duration::from_secs(2);
/// How long to wait for the first list of commands, and for more of them after each list.
const COMMANDS_LIMIT: Duration = Duration::from_millis(1500);
const COMMANDS_PAUSE: Duration = Duration::from_millis(600);

/// Who waits for the answer to the request with this number.
type Waiting = (u64, oneshot::Sender<Result<(), Refusal>>);

pub struct Talk {
    server: Server,
    can: Can,
    conversation: Mutex<Conversation>,
    runner: Runner,
    /// Models that the user named in the settings. They count although the agent does not list them.
    models: Vec<String>,
    options: Mutex<Map<String, Value>>,
    /// Waits for the agent to open the conversation.
    opening: Mutex<Option<Waiting>>,
    /// Weak, so that the events end when the program does.
    events: mpsc::WeakSender<Event>,
    /// Keeps the events open after the program ended, if the conversation cannot be opened again.
    kept: Mutex<Option<mpsc::Sender<Event>>>,
    /// Why there can be no more turns.
    over: Mutex<Option<String>>,
    /// Told when a turn ends.
    ended: watch::Sender<()>,
}

/// What a conversation is opened with.
pub struct Start {
    pub server: Server,
    pub can: Can,
    pub conversation: Conversation,
    pub runner: Runner,
    pub models: Vec<String>,
    pub options: Map<String, Value>,
}

impl Talk {
    /// Listens from now on. The conversation still has to be opened.
    pub fn new(
        start: Start,
        incoming: mpsc::UnboundedReceiver<Incoming>,
    ) -> (Arc<Self>, mpsc::Receiver<Event>) {
        let (sender, events) = mpsc::channel(256);
        let talk = Arc::new(Self {
            server: start.server,
            can: start.can,
            conversation: Mutex::new(start.conversation),
            runner: start.runner,
            models: start.models,
            options: Mutex::new(start.options),
            opening: Mutex::default(),
            events: sender.downgrade(),
            kept: Mutex::default(),
            over: Mutex::default(),
            ended: watch::Sender::default(),
        });
        tokio::spawn(listen(Arc::downgrade(&talk), incoming, sender));
        (talk, events)
    }

    /// Notes how the conversation can be opened again.
    pub fn save(&self, saved: Saved) {
        lock(&self.conversation).saved = Some(saved);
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
            Some(_) if self.can.load => "session/load",
            Some(_) if self.can.resume => "session/resume",
            Some(_) => {
                let error = format!("{ID} does not support ACP session resume");
                return Err(ProviderError(error));
            }
        };
        if let Some(earlier) = earlier {
            params["sessionId"] = earlier.into();
            lock(&self.conversation).resume(earlier);
        }
        let (sender, opened) = oneshot::channel();
        let number = self.server.next_number();
        *lock(&self.opening) = Some((number, sender));
        let sent = self.server.ask_in_order(number, method, &params);
        sent.map_err(|error| self.failed(error))?;
        let opened = opened.await.unwrap_or(Err(Refusal::Ended));
        opened.map_err(|error| self.failed(error))
    }

    /// Gives the conversation what the user chose for it, where the agent began with another
    /// value.
    pub async fn configure(
        &self,
        wanted: &super::conversation::Current,
        resumed: bool,
    ) -> Result<(), ProviderError> {
        let begun = self.look(|conversation| conversation.current.clone());
        if let Some(mode) = wanted.mode.as_deref().filter(|mode| !mode.is_empty())
            && begun.mode.as_deref() != Some(mode)
        {
            self.set_mode(mode).await?;
        }
        if let Some(model) = wanted.model.as_deref().filter(|model| !model.is_empty())
            && begun.model.as_deref() != Some(model)
            && !self.set_model(model).await?
        {
            tracing::warn!(model, "an ACP agent has no models; it keeps its usual one");
        }
        let now = self.look(|conversation| conversation.current.clone());
        let Some(level) = wanted.thinking.as_deref().filter(|level| !level.is_empty()) else {
            return Ok(());
        };
        if now.thinking.as_deref() == Some(level) {
            return Ok(());
        }
        let has = |level| self.look(|conversation| conversation.offer.takes(THINKING, level));
        if now.model != begun.model && !resumed && !has(level) {
            // It was meant for the model before.
            return Ok(());
        }
        match self.set_thinking(level).await {
            Err(Refusal::Refused { code, .. })
                if code == INVALID_PARAMS && resumed && self.has_levels() && !has(level) =>
            {
                tracing::warn!(level, "an ACP agent does not think like this any more");
                Ok(())
            }
            set => set.map_err(|error| self.failed(error)),
        }
    }

    fn has_levels(&self) -> bool {
        self.look(|conversation| conversation.offer.option(THINKING, None).is_some())
    }

    /// Why the program did not do something. If it is gone, this says how it ended.
    fn failed(&self, refusal: Refusal) -> ProviderError {
        let over = lock(&self.over).clone();
        match (refusal, over) {
            (Refusal::Ended, Some(why)) => ProviderError(why),
            (refusal, _) => failed(refusal),
        }
    }

    fn check_open(&self) -> Result<(), ProviderError> {
        match lock(&self.over).clone() {
            Some(why) => Err(ProviderError(why)),
            None => Ok(()),
        }
    }

    /// A mode that the agent does not have changes nothing.
    async fn set_mode(&self, mode: &str) -> Result<(), ProviderError> {
        let (session, listed, known, option) = self.look(|conversation| {
            let offer = &conversation.offer;
            let known = offer.modes().iter().any(|known| known.id == mode);
            let session = conversation.session().to_owned();
            (
                session,
                offer.lists_modes(),
                known,
                offer.option(MODE, None).cloned(),
            )
        });
        match (listed, option) {
            (false, None) => {
                let error = format!("{ID} does not expose ACP mode switching");
                return Err(ProviderError(error));
            }
            _ if !known => {
                tracing::warn!(mode, "an ACP agent has no such mode");
                return Ok(());
            }
            (false, Some(option)) => {
                let set = self.set_option(MODE, &option, mode).await;
                return set.map_err(|error| self.failed(error));
            }
            (true, _) => {}
        }
        let params = json!({ "sessionId": session, "modeId": mode });
        let set = self.server.ask("session/set_mode", params).await;
        set.map_err(|error| self.failed(error))?;
        lock(&self.conversation).current.mode = Some(mode.into());
        Ok(())
    }

    /// `false` if the agent does not let anybody choose. A model that it does not have changes
    /// nothing.
    async fn set_model(&self, model: &str) -> Result<bool, ProviderError> {
        let (session, listed, lists, takes, option) = self.look(|conversation| {
            let offer = &conversation.offer;
            let listed = offer.lists_model(model) || self.models.iter().any(|own| own == model);
            let takes = offer.takes(MODEL, model);
            let session = conversation.session().to_owned();
            let option = offer.option(MODEL, None).cloned();
            (session, listed, offer.lists_models(), takes, option)
        });
        match option {
            Some(option) if takes => {
                let set = self.set_option(MODEL, &option, model).await;
                set.map_err(|error| self.failed(error))?;
            }
            _ if listed => {
                let params = json!({ "sessionId": session, "modelId": model });
                let set = self.server.ask("session/set_model", params).await;
                set.map_err(|error| self.failed(error))?;
                lock(&self.conversation).current.model = Some(model.into());
            }
            None if !lists => return Ok(false),
            option => {
                let names = option.as_ref().map(names);
                tracing::warn!(model, ?names, "an ACP agent has no such model");
            }
        }
        Ok(true)
    }

    async fn set_thinking(&self, level: &str) -> Result<(), Refusal> {
        let option = self.look(|conversation| {
            let option = conversation.offer.option(THINKING, Some(level));
            option.cloned()
        });
        let option = option.ok_or_else(|| Refusal::Refused {
            code: 0,
            message: format!("{ID} does not expose ACP thought-level selection"),
        })?;
        self.set_option(THINKING, &option, level).await
    }

    async fn set_option(&self, category: &str, option: &Value, value: &str) -> Result<(), Refusal> {
        let session = self.look(|conversation| conversation.session().to_owned());
        let id = option["id"].as_str().unwrap_or_default();
        let params = json!({ "sessionId": session, "configId": id, "value": value });
        let answer = self.server.ask("session/set_config_option", params).await?;
        lock(&self.conversation).set_option(category, id, value, &answer);
        let happened = lock(&self.conversation).take();
        self.pass_on(happened).await;
        Ok(())
    }

    /// Gives the agent its answers and the daemon its events.
    async fn pass_on(&self, happened: Happened) {
        for (id, answer) in happened.answers {
            self.server.answer(&id, Ok(answer));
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

    /// Does what the agent asks for. The daemon answers at once or later, by itself.
    fn serve(self: &Arc<Self>, id: Value, method: String, params: Value) {
        let answer = match &*method {
            "session/request_permission" => {
                lock(&self.conversation).ask(id, &params);
                return;
            }
            "terminal/create" => self.runner.start(&params),
            "terminal/output" => self.runner.output(&params),
            "terminal/wait_for_exit" => {
                let ended = self.runner.wait(&params);
                let talk = Arc::downgrade(self);
                tokio::spawn(async move {
                    let answer = ended.await;
                    if let Some(talk) = talk.upgrade() {
                        talk.server.answer(&id, answer);
                    }
                });
                return;
            }
            "terminal/kill" | "terminal/release" | "fs/read_text_file" | "fs/write_text_file" => {
                let talk = Arc::downgrade(self);
                tokio::spawn(async move {
                    // The program is gone as soon as nobody needs the conversation.
                    let Some(talk) = talk.upgrade() else { return };
                    let answer = match &*method {
                        "terminal/kill" => talk.runner.stop(&params).await,
                        "terminal/release" => talk.runner.let_go(&params).await,
                        "fs/read_text_file" => read_file(&params).await,
                        _ => write_file(&params).await,
                    };
                    talk.server.answer(&id, answer);
                });
                return;
            }
            _ => Err(Refused::Unknown(method)),
        };
        self.server.answer(&id, answer);
    }

    fn take_in(self: &Arc<Self>, message: Incoming) {
        match message {
            Incoming::Request { id, method, params } => self.serve(id, method, params),
            Incoming::Notice { method, params } if method == "session/update" => {
                let commands = self.runner.printed();
                lock(&self.conversation).update(params, &commands);
            }
            Incoming::Notice { method, .. } => {
                tracing::debug!(method, "an ACP agent said something unknown");
            }
            Incoming::Finished {
                number,
                answer,
                details,
            } => {
                let commands = self.runner.printed();
                let opening = lock(&self.opening).take_if(|(waiting, _)| *waiting == number);
                match opening {
                    Some((_, opening)) => {
                        let opened = answer.map(|answer| {
                            lock(&self.conversation).opened(&answer, &commands);
                        });
                        drop(opening.send(opened));
                    }
                    None => lock(&self.conversation).finished(number, answer, details, &commands),
                }
            }
            Incoming::Ended(end) => {
                let idle = self.look(|conversation| conversation.turn().is_none());
                let why = disconnected(&end);
                // It was already over if the daemon ended the program itself.
                let mut over = lock(&self.over);
                if over.is_none() {
                    tracing::warn!(idle, why, "ACP agent process exited unexpectedly");
                    *over = Some(why);
                }
                drop(over);
                lock(&self.opening).take();
                let commands = self.runner.printed();
                lock(&self.conversation).lost(&end, &commands);
            }
        }
    }

    /// The agent does not stop, so its program has to.
    async fn stop_by_force(&self, turn: &str) {
        let why = if self.can.reopen() {
            "ACP agent was stopped after cancel timed out".to_owned()
        } else {
            format!(
                "Stopped unresponsive {ID} process after cancel timed out. This provider does not \
                 support session resume; start a new agent or reload to continue."
            )
        };
        *lock(&self.over) = Some(why.clone());
        let commands = self.runner.printed();
        // Before the program's end is known, which would look like a failure.
        lock(&self.conversation).stopped_by_force(turn, &commands);
        let mut happened = lock(&self.conversation).take();
        if !self.can.reopen() {
            let outcome = Outcome::Failed {
                error: why,
                code: None,
                details: None,
            };
            happened.events.push(Event {
                turn: String::new(),
                what: What::Ended(outcome),
            });
        }
        self.runner.stop_all().await;
        self.server.close().await;
        self.pass_on(happened).await;
        self.ended.send_replace(());
    }
}

/// Takes over what the program says until it ends or nobody needs the conversation any more.
async fn listen(
    talk: Weak<Talk>,
    mut incoming: mpsc::UnboundedReceiver<Incoming>,
    events: mpsc::Sender<Event>,
) {
    while let Some(message) = incoming.recv().await {
        let Some(talk) = talk.upgrade() else {
            return;
        };
        let is_over = matches!(message, Incoming::Ended(_));
        talk.take_in(message);
        let happened = lock(&talk.conversation).take();
        talk.pass_on(happened).await;
        talk.ended.send_replace(());
        if is_over && !talk.can.reopen() {
            *lock(&talk.kept) = Some(events.clone());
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
            let (session, happened) = {
                let mut conversation = lock(&self.conversation);
                conversation.begin(turn, number, prompt);
                (conversation.session().to_owned(), conversation.take())
            };
            self.pass_on(happened).await;
            let params = json!({
                "sessionId": session,
                "messageId": Uuid::new_v4().to_string(),
                "prompt": prompt.blocks.iter().map(block).collect::<Vec<_>>(),
            });
            let sent = self.server.ask_in_order(number, "session/prompt", &params);
            sent.map_err(|error| {
                lock(&self.conversation).abandon();
                self.failed(error)
            })
        })
    }

    fn repeated(&self) -> Option<Vec<Item>> {
        Some(lock(&self.conversation).repeated())
    }

    fn can_steer(&self) -> bool {
        false
    }

    fn steer<'a>(
        &'a self,
        _: &'a str,
        _: &'a Prompt,
    ) -> BoxFuture<'a, Result<bool, ProviderError>> {
        Box::pin(async { Ok(false) })
    }

    fn interrupt<'a>(&'a self, turn: &'a str) -> BoxFuture<'a, Result<(), ProviderError>> {
        Box::pin(async move {
            let mut ended = self.ended.subscribe();
            let runs = || self.look(|conversation| conversation.turn() == Some(turn));
            let (session, happened) = {
                let mut conversation = lock(&self.conversation);
                conversation.cancel_all_requests();
                (conversation.session().to_owned(), conversation.take())
            };
            self.pass_on(happened).await;
            if !runs() {
                return Ok(());
            }
            let told = self
                .server
                .tell("session/cancel", &json!({ "sessionId": session }));
            if let Err(error) = told {
                tracing::debug!(%error, "an ACP agent ended before it could stop");
            }
            let over = async {
                // `self` keeps the sender, so waiting for a change cannot fail.
                while runs() && ended.changed().await.is_ok() {}
            };
            if tokio::time::timeout(STOP_LIMIT, over).await.is_err() && runs() {
                self.stop_by_force(turn).await;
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
            let (session, happened) = {
                let mut conversation = lock(&self.conversation);
                conversation.answer(request, answer)?;
                (conversation.session().to_owned(), conversation.take())
            };
            self.pass_on(happened).await;
            if let Answer::Deny {
                interrupt: Some(true),
                ..
            } = answer
            {
                let stop = json!({ "sessionId": session });
                let told = self.server.tell("session/cancel", &stop);
                told.map_err(|error| self.failed(error))?;
            }
            Ok(None)
        })
    }

    fn change<'a>(&'a self, change: &'a Change) -> BoxFuture<'a, Result<Changed, ProviderError>> {
        Box::pin(async move {
            self.check_open()?;
            let before = self.look(|conversation| conversation.current.clone());
            let mut besides = vec![];
            match change {
                Change::Mode(mode) => self.set_mode(mode).await?,
                Change::Model(Some(model)) => {
                    if !self.set_model(model).await? {
                        let error = format!("{ID} does not expose ACP model selection");
                        return Err(ProviderError(error));
                    }
                }
                Change::Model(None) => lock(&self.conversation).current.model = None,
                Change::Thinking(Some(level)) => {
                    let set = self.set_thinking(level).await;
                    set.map_err(|error| self.failed(error))?;
                }
                Change::Thinking(None) => lock(&self.conversation).current.thinking = None,
                Change::Options(new) => {
                    let mut options = lock(&self.options).clone();
                    let value = |options: &Map<String, Value>, name: &str| {
                        options.get(name).cloned().unwrap_or_default()
                    };
                    let fixed = new
                        .iter()
                        .filter(|(name, new)| *name != ACCEPT && value(&options, name) != **new);
                    refuse_fixed_options(ID, fixed.map(|(name, _)| name))?;
                    paseo_core::agents::patch(&mut options, new);
                    check(&options)?;
                    let accepts = value(&options, ACCEPT) == true;
                    lock(&self.conversation).accepts = accepts;
                    *lock(&self.options) = options;
                }
            }
            let now = self.look(|conversation| conversation.current.clone());
            // The agent has the last word.
            if let (Change::Mode(wanted), Some(mode)) = (change, &now.mode)
                && wanted != mode
            {
                besides.push(Change::Mode(mode.clone()));
            }
            if let Change::Model(wanted) = change
                && *wanted != now.model
            {
                besides.push(Change::Model(now.model.clone()));
            }
            let wanted = match change {
                Change::Thinking(wanted) => wanted,
                _ => &before.thinking,
            };
            if *wanted != now.thinking {
                besides.push(Change::Thinking(now.thinking.clone()));
            }
            Ok(Changed {
                besides,
                settings: settings(),
                ..Changed::default()
            })
        })
    }

    fn commands(&self) -> BoxFuture<'_, Result<Option<Vec<Command>>, ProviderError>> {
        Box::pin(async {
            let end = Instant::now() + COMMANDS_LIMIT;
            loop {
                let known = self.look(|conversation| conversation.known.clone());
                let quiet = known.at.is_some_and(|at| at.elapsed() >= COMMANDS_PAUSE);
                if known.whole || quiet || Instant::now() >= end {
                    lock(&self.conversation).known.whole = true;
                    return Ok(Some(known.all));
                }
                tokio::time::sleep(Duration::from_millis(25)).await;
            }
        })
    }

    fn can_stop(&self) -> BoxFuture<'_, Result<bool, ProviderError>> {
        let is_busy = self.look(Conversation::is_busy) || self.runner.is_busy();
        Box::pin(async move { Ok(!is_busy) })
    }

    fn is_over(&self) -> bool {
        // Without a way back, the user keeps reading why nothing works any more.
        self.can.reopen() && (lock(&self.over).is_some() || self.server.has_ended())
    }

    fn close(&self) -> BoxFuture<'_, ()> {
        Box::pin(async {
            let was_over = lock(&self.over)
                .replace(format!("{ID} session is closed"))
                .is_some();
            let (session, runs, happened) = {
                let mut conversation = lock(&self.conversation);
                conversation.cancel_all_requests();
                let session = conversation.session().to_owned();
                (session, conversation.turn().is_some(), conversation.take())
            };
            self.pass_on(happened).await;
            let about = json!({ "sessionId": session });
            if !was_over && !session.is_empty() {
                if runs && let Err(error) = self.server.tell("session/cancel", &about) {
                    tracing::debug!(%error, "an ACP agent ended before it could stop");
                }
                if self.can.close {
                    let method = "session/close";
                    let closed = self.server.ask_within(CLOSE_LIMIT, method, about).await;
                    if let Err(error) = closed {
                        tracing::debug!(%error, "an ACP agent did not close its conversation");
                    }
                }
            }
            self.runner.stop_all().await;
            self.server.close().await;
        })
    }
}

pub fn block(block: &Block) -> Value {
    match block {
        Block::Typed(text) => json!({ "type": "text", "text": text }),
        Block::Picture(picture) => {
            json!({ "type": "image", "data": &*picture.data, "mimeType": picture.mime })
        }
        Block::Attached(attached) => json!({ "type": "text", "text": written(attached) }),
    }
}

pub async fn read_file(params: &Value) -> Result<Value, Refused> {
    let path = params["path"].as_str().unwrap_or_default();
    let bytes = tokio::fs::read(path).await;
    let bytes = bytes.map_err(|error| unread("open", path, &error))?;
    let text = String::from_utf8_lossy(&bytes);
    let number = |name: &str| params[name].as_u64().filter(|number| *number > 0);
    let (line, limit) = (number("line"), number("limit"));
    if line.is_none() && limit.is_none() {
        return Ok(json!({ "content": text }));
    }
    let size = |number: u64| usize::try_from(number).unwrap_or(usize::MAX);
    let lines = text
        .split('\n')
        .map(|line| line.strip_suffix('\r').unwrap_or(line));
    let lines = lines.skip(line.map_or(0, |line| size(line - 1)));
    let lines: Vec<_> = lines.take(limit.map_or(usize::MAX, size)).collect();
    Ok(json!({ "content": lines.join("\n") }))
}

pub async fn write_file(params: &Value) -> Result<Value, Refused> {
    let path = Path::new(params["path"].as_str().unwrap_or_default());
    if let Some(folder) = path.parent() {
        let made = tokio::fs::create_dir_all(folder).await;
        made.map_err(|error| unread("mkdir", &folder.to_string_lossy(), &error))?;
    }
    let content = params["content"].as_str().unwrap_or_default();
    let written = tokio::fs::write(path, content).await;
    written.map_err(|error| unread("open", &path.to_string_lossy(), &error))?;
    Ok(json!({}))
}

/// Why a file could not be used, in the words that agents get from Paseo.
fn unread(what: &str, path: &str, error: &std::io::Error) -> Refused {
    use std::io::ErrorKind;
    let why = match error.kind() {
        ErrorKind::NotFound => "ENOENT: no such file or directory",
        ErrorKind::PermissionDenied => "EACCES: permission denied",
        ErrorKind::IsADirectory => {
            return Refused::Failed("EISDIR: illegal operation on a directory, read".into());
        }
        ErrorKind::NotADirectory => "ENOTDIR: not a directory",
        _ => return Refused::Failed(error.to_string()),
    };
    Refused::Failed(format!("{why}, {what} '{path}'"))
}
