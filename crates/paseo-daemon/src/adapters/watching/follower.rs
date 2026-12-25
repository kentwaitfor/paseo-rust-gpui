//! Runs what keeps track of a watched folder, on a thread of its own, because it reads the disk.

use std::sync::Arc;
use std::sync::mpsc::{Receiver, RecvTimeoutError};
use std::time::Instant;

use tokio::sync::oneshot;

use super::{Shared, WatchError};

/// Keeps track of a folder. An error ends it.
pub trait Follower {
    /// Looks at everything that is there when the watch starts, or once other paths are ignored.
    fn look(&mut self, first: bool) -> Result<(), WatchError>;

    fn take(&mut self, event: notify::Event) -> Result<(), WatchError>;

    /// When [`Self::check`] wants to run, if nothing else comes first.
    fn due(&self) -> Option<Instant>;

    /// Looks again at what may have changed in a way that no event told.
    fn check(&mut self) -> Result<(), WatchError>;
}

pub enum Message {
    Event(notify::Result<notify::Event>),
    /// Other paths are ignored now.
    Ignored(oneshot::Sender<Result<(), WatchError>>),
    End,
}

/// Runs until the watch ends. `ready` gets the result of the first look.
pub fn run(
    mut follower: impl Follower,
    messages: &Receiver<Message>,
    shared: &Arc<Shared>,
    ready: oneshot::Sender<Result<(), WatchError>>,
) {
    let first = follower.look(true);
    let failed = first.is_err();
    if ready.send(first).is_err() || failed {
        return;
    }
    while !shared.is_over() {
        let message = match follower.due() {
            Some(due) => messages.recv_timeout(due.saturating_duration_since(Instant::now())),
            None => messages.recv().map_err(|_| RecvTimeoutError::Disconnected),
        };
        let done = match message {
            Ok(Message::Event(Ok(event))) => follower.take(event),
            Ok(Message::Event(Err(error))) => Err(super::failed(&error)),
            Ok(Message::Ignored(done)) => {
                let result = follower.look(false);
                let _ = done.send(result.clone());
                result
            }
            Err(RecvTimeoutError::Timeout) => follower.check(),
            Ok(Message::End) | Err(RecvTimeoutError::Disconnected) => return,
        };
        if let Err(error) = done {
            return shared.fail(error);
        }
    }
}
