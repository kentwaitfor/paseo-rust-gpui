//! What the daemon needs from an AI provider. Each provider is an adapter behind this port.

use std::sync::Arc;

use futures_util::future::BoxFuture;
use paseo_core::agents::{About, Answer, Catalog, Config, Outcome, Request, Saved, Session, Usage};
use paseo_core::timeline::Item;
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
    /// The provider can go back to the conversation from now on.
    Saved(Saved),
    Item(Item),
    /// What the turn used so far.
    Used(Usage),
    /// The provider waits for the user.
    Asked(Box<Request>),
    /// The answer to a request took effect, or the provider no longer needs one.
    Answered {
        request: String,
        answer: Answer,
    },
    /// Always the last event of a turn.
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

pub trait Provider: Send + Sync {
    fn about(&self) -> About;

    /// What the provider offers in a folder. `None` if it is not installed.
    fn catalog<'a>(&'a self, cwd: &'a str)
    -> BoxFuture<'a, Result<Option<Catalog>, ProviderError>>;

    fn open(&self, opening: Opening) -> BoxFuture<'_, Result<Opened, ProviderError>>;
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

    /// Ends the conversation in good order, so that the provider can save it.
    fn close(&self) -> BoxFuture<'_, ()> {
        Box::pin(async {})
    }
}
