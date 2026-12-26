//! What the daemon needs from an AI provider. Each provider is an adapter behind this port.

use std::path::PathBuf;
use std::sync::Arc;

use futures_util::future::BoxFuture;
use paseo_core::agents::subagents;
use paseo_core::agents::{
    About, Answer, Block, Catalog, Change, Command, Config, Earlier, Mode, Outcome, Prompt,
    Request, Saved, Session, Setting, Thinking, Usage, Variables, Work,
};
use paseo_core::program_updates::{self, Check, Piece};
use paseo_core::timeline::{Cut, Item, Metric};
use serde_json::{Map, Value};
use tokio::sync::mpsc;
use uuid::Uuid;

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("{0}")]
pub struct ProviderError(pub String);

/// Something that happened in a turn. Every event names its turn, because the last events of an
/// ended turn can arrive after the next one started.
#[derive(Debug, Clone, PartialEq)]
pub struct Event {
    /// Empty if it happened between turns.
    pub turn: String,
    pub what: What,
}

#[derive(Debug, Clone, PartialEq)]
pub enum What {
    /// The provider began this turn by itself.
    Began,
    /// The provider can go back to the conversation from now on.
    Saved(Saved),
    /// There is more to save about the conversation that is open already.
    Remembered(Saved),
    Item(Item),
    /// The provider has these messages, all together under this name and with this text. There are none if nobody gave
    /// the prompt an id.
    Named {
        messages: Vec<String>,
        name: String,
        text: String,
    },
    /// What the turn used so far.
    Used(Usage),
    /// What the provider measured since it opened the conversation.
    Measured(Vec<Metric>),
    /// The provider changed the mode, by itself or because of an answer.
    Mode(String),
    /// All modes that the provider offers from now on. The agent keeps the mode that it is in, also
    /// if it is no longer among them.
    Modes(Vec<Mode>),
    /// The provider changed how hard the model thinks, by itself or together with something else.
    /// `None` if nothing is chosen any more.
    Thinking(Option<String>),
    /// The model that the provider chose for a conversation without one, and its settings.
    Model {
        id: String,
        settings: Vec<Setting>,
    },
    /// What the provider's settings are set to, where the provider decided that.
    Options(Map<String, Value>),
    /// One of [`Session::facts`]. Clients see it with the next change.
    Fact {
        name: String,
        value: Value,
    },
    /// Everything that goes on in the background now. `None` if nobody knows any more.
    Background(Option<Vec<Work>>),
    /// Something about a helper that the provider started by itself.
    Subagent(subagents::Change),
    /// The provider waits for the user.
    Asked(Box<Request>),
    /// The answer to a request took effect, or the provider no longer needs one.
    Answered {
        request: String,
        answer: Answer,
    },
    /// Always the last event of a turn. Between turns only a failure counts.
    Ended(Outcome),
}

/// What goes back to an earlier message.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Extent {
    Conversation,
    /// The files that the agent changed.
    Files,
    Both,
}

/// What the provider did to go back.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Rewound {
    /// What is left of the conversation. `None` if only the files went back, or if the provider
    /// cannot tell before the conversation is opened again.
    pub cut: Option<Cut>,
    /// The conversation goes on under this name.
    pub saved: Option<Saved>,
}

/// A conversation that is ready for its first message.
pub struct Opened {
    pub session: Session,
    pub events: mpsc::Receiver<Event>,
    pub handle: Arc<dyn Handle>,
}

/// What a conversation is opened with.
#[derive(Debug, Clone, Default)]
pub struct Opening {
    /// The agent's id, for the programs that it starts.
    pub agent: String,
    pub workspace: Option<String>,
    pub cwd: String,
    pub config: Config,
    /// What somebody chose for this agent's program. They count more than the user's settings.
    pub variables: Variables,
    /// Whether the tool server with the daemon's name in `config` is the daemon's own, and not one of
    /// the user's.
    pub has_own_tools: bool,
    /// The title that somebody chose for a new conversation, or any title that the agent has when it
    /// moves here. A later one does not change it, as in Paseo.
    pub title: Option<String>,
    /// An earlier conversation to go on with.
    pub resume: Option<Session>,
    /// What the user has not answered yet, although the program that asked has ended.
    pub waiting: Vec<Unanswered>,
    /// Nobody goes back to this conversation, so the provider does not have to save it.
    pub passing: bool,
}

/// A request that waits for the user.
#[derive(Debug, Clone, PartialEq)]
pub struct Unanswered {
    pub request: Request,
    /// The turn that its row belongs to.
    pub turn: Option<String>,
}

/// Which earlier conversations a list is for.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Search {
    /// Only those that began in this folder.
    pub cwd: Option<String>,
    pub limit: usize,
    /// How many to look at, because some of them may not count.
    pub scan: usize,
}

/// A row of an earlier conversation.
#[derive(Debug, Clone, PartialEq)]
pub struct Row {
    pub item: Item,
    pub at: Option<String>,
}

/// An earlier conversation.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Past {
    /// The name that the user gave it.
    pub title: Option<String>,
    /// See [`Session::metadata`].
    pub metadata: Map<String, Value>,
    /// What it was used with, if the provider says so.
    pub model: Option<String>,
    pub mode: Option<String>,
    pub thinking: Option<String>,
    pub options: Map<String, Value>,
    pub rows: Vec<Row>,
    /// What is known about the helpers in it, in order.
    pub subagents: Vec<subagents::Change>,
}

/// How hard a model can think.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Levels {
    pub all: Vec<Thinking>,
    pub usual: Option<String>,
}

/// How a conversation is after a change.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Changed {
    /// What else changed, because the provider says it in another way or cannot have both.
    pub besides: Vec<Change>,
    /// See [`Session::settings`].
    pub settings: Vec<Setting>,
    /// New values for some of [`Session::facts`].
    pub facts: Map<String, Value>,
    /// Something that the user should know.
    pub notice: Option<&'static str>,
}

/// What a thinking level that comes too late for the running turn is answered with.
pub const THINKING_LATER: &str = "Thinking level applies next turn";

/// Refuses options that a provider only takes when it opens a conversation.
pub fn refuse_fixed_options<'a>(
    provider: &str,
    names: impl IntoIterator<Item = &'a String>,
) -> Result<(), ProviderError> {
    let why = "cannot change on a running session; it applies when the agent is opened";
    let issues: Vec<_> = names.into_iter().map(|name| (&**name, why)).collect();
    match issues.is_empty() {
        true => Ok(()),
        false => Err(invalid_options(provider, &issues)),
    }
}

/// Says in Paseo's words what is wrong with some options.
pub fn invalid_options(provider: &str, issues: &[(&str, &str)]) -> ProviderError {
    let issues = issues.iter();
    let issues = issues.map(|(name, why)| (option_in("", name), (*why).to_owned()));
    invalid_at(provider, &issues.collect::<Vec<_>>())
}

/// Where an option is, inside of the one at `path`. The path of all options is empty.
pub fn option_in(path: &str, name: &str) -> String {
    let mut letters = name.chars();
    let first = |c: char| c.is_ascii_alphabetic() || c == '_' || c == '$';
    let plain =
        letters.next().is_some_and(first) && letters.all(|c| first(c) || c.is_ascii_digit());
    match plain {
        true => format!("{path}.{name}"),
        false => format!("{path}[{}]", Value::from(name)),
    }
}

/// Like [`invalid_options`], with paths of [`option_in`] instead of names.
pub fn invalid_at(provider: &str, issues: &[(String, String)]) -> ProviderError {
    let issues = issues.iter();
    let issues = issues.map(|(path, why)| format!("providerOptions{path}: {why}"));
    let issues: Vec<_> = issues.collect();
    let issues = issues.join("; ");
    ProviderError(format!(
        "Invalid providerOptions for '{provider}': {issues}"
    ))
}

/// Web pages of the provider.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Pages {
    pub install: &'static str,
    pub update: Option<&'static str>,
}

/// Whether a provider's program is there.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Installation {
    Missing,
    /// The version is not known if the user chose a program that says nothing about it.
    Present {
        version: Option<String>,
    },
}

/// Knows where to ask for the latest release of a provider's program. This goes online.
pub trait Checker: Send + Sync {
    /// Compares it with the installed version. `None` if the program did not tell its version.
    fn check(&self, installed: Option<String>) -> BoxFuture<'_, Result<Check, ProviderError>>;
}

/// Takes what an updater writes.
pub type Report<'a> = &'a (dyn Fn(Piece) + Send + Sync);
/// Ends when the daemon stops.
pub type Stop = BoxFuture<'static, ()>;

/// Runs the program's own updater. Only ever used because the user asked for it.
pub trait Updater: Send + Sync {
    fn update<'a>(
        &'a self,
        report: Report<'a>,
        stop: Stop,
    ) -> BoxFuture<'a, Result<program_updates::Outcome, ProviderError>>;
}

pub trait Provider: Send + Sync {
    fn about(&self) -> About;

    /// What the provider offers in a folder. `None` if it is not installed.
    fn catalog<'a>(&'a self, cwd: &'a str)
    -> BoxFuture<'a, Result<Option<Catalog>, ProviderError>>;

    /// Whether the folder makes no difference to [`Provider::catalog`].
    fn offers_same_everywhere(&self) -> bool {
        false
    }

    /// Whether only the user can have [`Provider::catalog`] asked again, because it takes long.
    /// Others are asked again from time to time.
    fn is_slow_to_ask(&self) -> bool {
        false
    }

    /// The vendor's program on this machine, if it is known. Another one can offer something else.
    fn program(&self) -> Option<PathBuf> {
        None
    }

    /// Whether the vendor's program is on this machine and starts. Asking runs it for a moment.
    fn is_there(&self) -> BoxFuture<'_, Result<bool, ProviderError>> {
        Box::pin(async { Ok(true) })
    }

    fn open(&self, opening: Opening) -> BoxFuture<'_, Result<Opened, ProviderError>>;

    /// Whether a program that ended is started again as a part of the next turn. If that fails, the
    /// message is in the conversation next to the error. Otherwise nothing is left of it.
    fn reopens_in_turn(&self) -> bool {
        false
    }

    /// Whether clients hear of a conversation as soon as it is open. They hear of it once more, as of
    /// others, when its first turn starts.
    fn tells_of_opening(&self) -> bool {
        false
    }

    /// Takes an answer to a request that nobody waits for. The error is for whoever answered.
    fn answered_in_vain(&self, request: &str) -> Result<(), ProviderError> {
        let error = format!("No pending permission request with id '{request}'");
        Err(ProviderError(error))
    }

    /// Whether tool calls without a result count as canceled once the conversation closes. This
    /// holds also for those that somebody outside Paseo may still wait for.
    fn gives_up_calls(&self) -> bool {
        false
    }

    /// The settings that a conversation would have. `None` if one has to be opened to know this.
    fn settings_before<'a>(
        &'a self,
        _config: &'a Config,
    ) -> BoxFuture<'a, Result<Option<Vec<Setting>>, ProviderError>> {
        Box::pin(async { Ok(None) })
    }

    /// The options that an agent runs with: the user's usual ones, with its own over them.
    fn options(&self, own: Map<String, Value>) -> Map<String, Value> {
        own
    }

    /// Refuses options that no conversation could be opened with. The user's usual ones count too.
    fn check(&self, _own: &Map<String, Value>) -> Result<(), ProviderError> {
        Ok(())
    }

    /// Whether the provider asks nobody with these options, whatever the mode is.
    fn asks_nobody(&self, _options: &Map<String, Value>) -> bool {
        false
    }

    /// The option that makes [`Provider::asks_nobody`] true, if new agents can begin with it instead
    /// of a mode.
    fn silencer(&self) -> Option<&'static str> {
        None
    }

    /// Puts what new agents begin with into today's terms, if it is in those of an older version.
    fn modernize(&self, _mode: &mut Option<String>, _options: &mut Map<String, Value>) {}

    /// Whether an agent can have tool servers of its own.
    fn takes_tool_servers(&self) -> bool {
        false
    }

    /// Whether an agent can have instructions of its own.
    fn takes_instructions(&self) -> bool {
        false
    }

    /// How hard a model can think that the user named in the settings. `None` if this is unknown.
    fn thinking(&self, _model: &str) -> Option<Levels> {
        None
    }

    /// Conversations to go on with, the last changed first. `None` if the provider cannot say.
    fn earlier(
        &self,
        _search: Search,
    ) -> BoxFuture<'_, Result<Option<Vec<Earlier>>, ProviderError>> {
        Box::pin(async { Ok(None) })
    }

    /// Reads an earlier conversation. `None` if the provider cannot do that.
    fn past<'a>(
        &'a self,
        _session: &'a str,
        _cwd: &'a str,
    ) -> BoxFuture<'a, Result<Option<Past>, ProviderError>> {
        Box::pin(async { Ok(None) })
    }

    /// Reads what a conversation holds that was just opened again.
    fn replay<'a>(
        &'a self,
        session: &'a str,
        cwd: &'a str,
    ) -> BoxFuture<'a, Result<Past, ProviderError>> {
        Box::pin(async move { Ok(self.past(session, cwd).await?.unwrap_or_default()) })
    }

    /// Where people learn how to install it. `None` if there is nothing to install.
    fn pages(&self) -> Option<Pages> {
        None
    }

    /// Looks whether it is installed now. Only asked if there are [`Provider::pages`].
    fn inspect(&self) -> BoxFuture<'_, Result<Installation, ProviderError>> {
        Box::pin(async { Ok(Installation::Missing) })
    }

    /// `None` if nobody knows where the latest release is named.
    fn checker(&self) -> Option<&dyn Checker> {
        None
    }

    /// `None` if the program cannot update itself.
    fn updater(&self) -> Option<&dyn Updater> {
        None
    }

    /// Tells people who look for a fault what this daemon finds of it. `None` if it cannot say.
    fn report(&self) -> BoxFuture<'_, Option<String>> {
        Box::pin(async { None })
    }

    /// Puts a closed conversation away in the provider's own lists, or brings it back.
    fn put_away<'a>(
        &'a self,
        _session: &'a Session,
        _away: bool,
    ) -> BoxFuture<'a, Result<(), ProviderError>> {
        Box::pin(async { Ok(()) })
    }
}

/// The names of the messages in a prompt for a provider that has none of its own: they keep those
/// that the app gave them. One without a name gets a new one.
pub fn own_names(prompt: &Prompt) -> Vec<What> {
    let texts = prompt.blocks.iter().filter_map(|block| match block {
        Block::Typed(text) => Some(&**text),
        Block::Attached(attached) if attached["type"] == "text" => attached["text"].as_str(),
        _ => None,
    });
    let text: String = texts.collect();
    if text.trim().is_empty() {
        return vec![];
    }
    let named = |id: &String| What::Named {
        messages: vec![id.clone()],
        name: id.clone(),
        text: text.clone(),
    };
    if prompt.ids.is_empty() {
        return vec![What::Named {
            messages: vec![],
            name: Uuid::new_v4().to_string(),
            text,
        }];
    }
    prompt.ids.iter().map(named).collect()
}

/// Controls an open conversation. Dropping it ends the provider's process or task at once.
pub trait Handle: Send + Sync {
    /// Gives the message to the provider. The turn's events follow, ending with [`What::Ended`].
    /// After an error there are none.
    fn prompt<'a>(
        &'a self,
        turn: &'a str,
        prompt: &'a Prompt,
    ) -> BoxFuture<'a, Result<(), ProviderError>>;

    /// Whether [`Handle::steer`] can work at all.
    fn can_steer(&self) -> bool;

    /// Adds a message to the running turn. `false` if the provider does not take it now, and then
    /// nothing happened.
    fn steer<'a>(
        &'a self,
        turn: &'a str,
        prompt: &'a Prompt,
    ) -> BoxFuture<'a, Result<bool, ProviderError>>;

    /// Stops the turn. [`What::Ended`] follows. A turn that is already over is not an error.
    fn interrupt<'a>(&'a self, turn: &'a str) -> BoxFuture<'a, Result<(), ProviderError>>;

    /// Ends the whole program, because it does not react to [`Handle::interrupt`], which nobody waits
    /// for any more. [`What::Ended`] follows, and the next message opens the conversation again.
    /// `None` if the provider has no such way.
    fn end_program<'a>(&'a self, _turn: &'a str) -> Option<BoxFuture<'a, ()>> {
        None
    }

    /// Passes on the user's answer. [`What::Answered`] follows. If the agent needs a new turn for
    /// what the user allowed, this returns what to begin it with.
    fn answer<'a>(
        &'a self,
        request: &'a str,
        answer: &'a Answer,
    ) -> BoxFuture<'a, Result<Option<Prompt>, ProviderError>>;

    /// Changes the conversation. Options have their final values, and `null` takes one away. After
    /// an error everything is as before.
    fn change<'a>(&'a self, change: &'a Change) -> BoxFuture<'a, Result<Changed, ProviderError>>;

    /// What a message can begin with. `None` if the provider has no such list.
    fn commands(&self) -> BoxFuture<'_, Result<Option<Vec<Command>>, ProviderError>> {
        Box::pin(async { Ok(None) })
    }

    /// Runs a command beside the turns. `None` if the message needs a turn. The command may have
    /// nothing to say.
    fn aside<'a>(&'a self, _text: &'a str) -> Option<BoxFuture<'a, Option<String>>> {
        None
    }

    /// Goes back to before a message, under the name that [`What::Named`] gave it. No turn runs.
    /// After an error everything is as before.
    fn rewind<'a>(
        &'a self,
        _message: &'a str,
        extent: Extent,
    ) -> BoxFuture<'a, Result<Rewound, ProviderError>> {
        Box::pin(async move {
            let what = extent.name();
            Err(ProviderError(format!(
                "Provider does not support rewinding {what}"
            )))
        })
    }

    /// What the provider repeated when it opened the conversation again. It tells that only once.
    /// `None` if [`Provider::replay`] knows it.
    fn repeated(&self) -> Option<Vec<Item>> {
        None
    }

    /// The names of all messages of the user in the conversation, in order.
    fn messages(&self) -> BoxFuture<'_, Result<Vec<String>, ProviderError>> {
        Box::pin(async { Ok(vec![]) })
    }

    /// Whether it can stop single things that go on in the background.
    fn can_stop_work(&self) -> bool {
        false
    }

    /// Stops one thing that goes on in the background, and waits until it is over.
    fn stop_work<'a>(&'a self, _id: &'a str) -> BoxFuture<'a, Result<(), ProviderError>> {
        Box::pin(async { Err(ProviderError("Background work cannot be stopped".into())) })
    }

    /// The requests that wait for the user although no turn runs, as after a restart.
    fn waiting(&self) -> Vec<Request> {
        vec![]
    }

    /// Whether nothing goes on in the provider's program that ends with it. An error if nobody
    /// knows.
    fn can_stop(&self) -> BoxFuture<'_, Result<bool, ProviderError>> {
        Box::pin(async { Ok(true) })
    }

    /// As in Paseo, some agents never count as idle after their conversation ended by itself. They
    /// stay as they are until the next message.
    fn stays_after_end(&self) -> bool {
        false
    }

    /// Whether the conversation has ended, so that nothing can be sent any more. The end of its
    /// events may still be on the way.
    fn is_over(&self) -> bool {
        false
    }

    /// Ends the conversation in good order, so that the provider can save it.
    fn close(&self) -> BoxFuture<'_, ()> {
        Box::pin(async {})
    }
}
