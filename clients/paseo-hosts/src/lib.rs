//! What a person types to reach a daemon, and what it means, as in Paseo's app.
//!
//! [`DirectConnection`] is what the form for a direct connection holds, [`Pairing`] what the one for
//! a pairing link holds, [`RemoteSsh`] what is typed to go through SSH, and [`Registry`] the daemons that the app knows. Nothing here draws or
//! connects. What may hold a password never shows it in its debug text.

mod address;
mod appearance;
mod direct;
mod javascript;
mod offer;
mod pairing;
mod refusal;
mod refusals;
mod registry;
mod relayed;
mod route;
mod ssh;
pub mod way_finder;

pub use address::{Endpoint, NotATcpUri};
pub use appearance::{Appearance, Badge, Color, Look, Machine};
pub use direct::{DirectConnection, DirectForm, DirectUri, Edit, Mode, Prompt, Target};
pub use offer::{NotAnOffer, Offer, is_pairing_link};
pub use pairing::{NoLink, Pairing};
pub use refusal::{CANNOT_CONNECT, Refusal, best_reason, describe_failure};
pub use refusals::Refusals;
pub use registry::{
    Connection, Direct, Host, NotARegistry, REGISTRY, Reached, Registry, ServerId, SocketPath,
    UNREADABLE_REGISTRY,
};
pub use relayed::{About, DaemonKey, Question, RelayRoute, Relayed};
pub use route::{Route, latency, place};
pub use ssh::{NotSsh, RemoteSsh, SshHost};

/// A password for a daemon.
#[derive(Clone, PartialEq, Eq)]
pub struct Password(String);

impl Password {
    /// An empty text is no password.
    pub fn new(text: impl Into<String>) -> Option<Self> {
        let text = text.into();
        (!text.is_empty()).then_some(Self(text))
    }

    /// Paseo leaves out the space around a password that goes with a direct connection.
    pub fn trimmed(&self) -> Option<Self> {
        Self::new(javascript::trim(&self.0))
    }

    pub fn reveal(&self) -> &str {
        &self.0
    }
}

impl std::fmt::Debug for Password {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Password(hidden)")
    }
}
