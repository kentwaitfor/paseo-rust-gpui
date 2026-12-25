//! Lists that stay the same as the daemon's.
//!
//! The daemon numbers every change to such a list. A client that knows the number of its last
//! change can ask for only what came after it, which is quick after a lost connection. An update
//! names the change before it too, so a client notices a gap, holds back what came after, and asks
//! for what it missed.
//!
//! Paseo's own client could also page through such a list or keep it on disk. Nothing in Paseo does
//! either, so this does not.

mod collection;
mod lists;
mod overlays;
mod partition;
mod resources;

pub use collection::{Changes, Collection, Numbered, Removed, Snapshot};
pub use lists::{Lists, WatchId};
pub use overlays::{Overlay, OverlayId};
pub use partition::{Shown, Status};
pub use resources::{AgentArchive, AgentQueue, WorkspaceArchive};

use std::cmp::Ordering;
use std::fmt::Debug;

use paseo_protocol::{SessionInboundMessage, SessionOutboundMessage};

use crate::questions::RequestId;

/// A place in the changes of one list. Numbers only compare within an epoch, because the daemon
/// starts over when it has to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Cursor {
    pub epoch: String,
    pub seq: i64,
}

/// A list that the daemon keeps in sync, and how it travels.
pub trait Resource: Clone + Debug + Send + Sync + 'static {
    type Item: Clone + Debug + PartialEq + Send + Sync;
    /// What the list says about itself.
    type About: Clone + Debug + PartialEq + Send + Sync;
    type Response;
    const NAME: &'static str;
    const ANSWER: &'static str;

    /// Tells it from other lists of its kind.
    fn key(&self) -> &str;
    fn id(item: &Self::Item) -> &str;
    fn order(left: &Self::Item, right: &Self::Item) -> Ordering;

    /// Asks for what came after a place, or for the whole list.
    fn request(
        &self,
        id: &RequestId,
        subscribes: bool,
        after: Option<&Cursor>,
    ) -> SessionInboundMessage;
    fn response(message: &SessionOutboundMessage) -> Option<&Self::Response>;
    /// The answer, or why the daemon refused.
    fn answer(response: &Self::Response) -> Result<Answer<Self>, String>;
    fn update(message: &SessionOutboundMessage) -> Option<Update<Self>>;
}

/// What the daemon answers. Either part can be missing, which is a fault of the daemon.
#[derive(Debug, Clone)]
pub struct Answer<R: Resource> {
    pub content: Option<Content<R>>,
    pub cursor: Option<Cursor>,
    /// There is more to ask for.
    pub has_newer: bool,
}

#[derive(Debug, Clone)]
pub enum Content<R: Resource> {
    All(Snapshot<R>),
    Changes(Changes<R>),
}

#[derive(Debug, Clone)]
pub struct Update<R: Resource> {
    pub cursor: Cursor,
    /// The change before it. Whoever does not know that one missed something.
    pub after: i64,
    pub changes: Changes<R>,
}
