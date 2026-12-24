//! What the daemon needs from an AI provider. Each provider is an adapter behind this port.

use std::sync::Arc;

use futures_util::future::BoxFuture;
use paseo_core::agents::{
    About, Answer, Catalog, Command, Config, Earlier, Outcome, Request, Saved, Session, Setting,
    Thinking, Usage,
};
use paseo_core::timeline::{Item, Metric};
use serde_json::{Map, Value};
use tokio::sync::mpsc;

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
    Item(Item),
    /// What the turn used so far.
    Used(Usage),
    /// What the provider measured since it opened the conversation.
    Measured(Vec<Metric>),
    /// The provider changed the mode, by itself or because of an answer.
    Mode(String),
    /// The model that the provider chose for a conversation without one, and its settings.
    Model {
        id: String,
        settings: Vec<Setting>,
    },
    /// One of [`Session::facts`]. Clients see it with the next change.
    Fact {
        name: String,
        value: Value,
    },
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
    pub cwd: String,
    pub config: Config,
    /// An earlier conversation to go on with.
    pub resume: Option<Session>,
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
    pub rows: Vec<Row>,
}

/// How hard a model can think.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Levels {
    pub all: Vec<Thinking>,
    pub usual: Option<String>,
}

pub trait Provider: Send + Sync {
    fn about(&self) -> About;

    /// What the provider offers in a folder. `None` if it is not installed.
    fn catalog<'a>(&'a self, cwd: &'a str)
    -> BoxFuture<'a, Result<Option<Catalog>, ProviderError>>;

    fn open(&self, opening: Opening) -> BoxFuture<'_, Result<Opened, ProviderError>>;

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
}

/// Controls an open conversation. Dropping it ends the provider's process or task at once.
pub trait Handle: Send + Sync {
    /// Gives the message to the provider. The turn's events follow, ending with [`What::Ended`].
    /// After an error there are none.
    fn prompt<'a>(
        &'a self,
        turn: &'a str,
        text: &'a str,
    ) -> BoxFuture<'a, Result<(), ProviderError>>;

    /// Whether [`Handle::steer`] can work at all.
    fn can_steer(&self) -> bool;

    /// Adds a message to the running turn. `false` if the provider does not take it now, and then
    /// nothing happened.
    fn steer<'a>(
        &'a self,
        turn: &'a str,
        text: &'a str,
    ) -> BoxFuture<'a, Result<bool, ProviderError>>;

    /// Stops the turn. [`What::Ended`] follows. A turn that is already over is not an error.
    fn interrupt<'a>(&'a self, turn: &'a str) -> BoxFuture<'a, Result<(), ProviderError>>;

    /// Passes on the user's answer. [`What::Answered`] follows.
    fn answer<'a>(
        &'a self,
        request: &'a str,
        answer: &'a Answer,
    ) -> BoxFuture<'a, Result<(), ProviderError>>;

    /// What a message can begin with. `None` if the provider has no such list.
    fn commands(&self) -> BoxFuture<'_, Result<Option<Vec<Command>>, ProviderError>> {
        Box::pin(async { Ok(None) })
    }

    /// Ends the conversation in good order, so that the provider can save it.
    fn close(&self) -> BoxFuture<'_, ()> {
        Box::pin(async {})
    }
}
