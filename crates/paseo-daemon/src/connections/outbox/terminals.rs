//! News about terminals: lists of them, and what they show.

use std::sync::atomic::Ordering;

use paseo_protocol::{
    DaemonFrame, ScriptStatusUpdateMessage, ScriptStatusUpdateMessagePayload,
    SessionEventSubscription as Event, SessionOutboundMessage,
};
use paseo_terminals::Id;
use tokio::sync::{mpsc, oneshot};
use uuid::Uuid;

use super::{Outbox, Outgoing, Waiting};
use crate::connections::server_info::session;
use crate::connections::terminal_streams::{Frame, Seat, Slot};
use crate::connections::{Daemon, describe, lists};
use crate::terminals::is_within;

/// A list of terminals that the client follows.
#[derive(Debug, Clone)]
pub struct WantedTerminals {
    pub id: String,
    pub filter: TerminalFilter,
}

/// Which terminals are in a list. All of them, if it says nothing.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TerminalFilter {
    pub cwd: Option<String>,
    pub workspace: Option<String>,
}

/// The terminals that a client shows.
#[derive(Default)]
pub struct Shown {
    streams: Vec<Stream>,
    /// Where to look for a free number, so that one is not used again at once.
    next: u8,
}

pub struct Stream {
    pub subscription: String,
    terminal: Id,
    slot: Slot,
    /// Dropped when the client wants no more.
    _seat: oneshot::Sender<()>,
}

/// The client shows as many terminals as a connection can have.
#[derive(Debug)]
pub struct NoSlot;

impl Shown {
    pub fn count(&self) -> usize {
        self.streams.len()
    }

    /// Whether there was such a stream.
    pub fn leave(&mut self, which: impl Fn(&Stream) -> bool) -> bool {
        let before = self.streams.len();
        self.streams.retain(|one| !which(one));
        self.streams.len() < before
    }

    fn free(&mut self) -> Option<Slot> {
        let from = self.next;
        let mut slots = (0..=u8::MAX).map(|step| Slot(from.wrapping_add(step)));
        let slot = slots.find(|slot| self.streams.iter().all(|one| one.slot != *slot))?;
        self.next = slot.0.wrapping_add(1);
        Some(slot)
    }
}

impl Outbox {
    /// Old clients have one list for each folder and workspace.
    pub fn follow_terminals(&self, filter: TerminalFilter) -> WantedTerminals {
        let one = WantedTerminals {
            id: Uuid::new_v4().to_string(),
            filter,
        };
        let terminals = &mut self.wanted().terminals;
        if self.form.old.is_some() {
            terminals.retain(|old| old.filter != one.filter);
        }
        terminals.push(one.clone());
        one
    }

    /// For old clients, which do not know the names of their subscriptions.
    pub fn leave_terminals(&self, filter: &TerminalFilter) {
        self.wanted().terminals.retain(|one| one.filter != *filter);
    }

    pub(super) async fn terminals(&self, cwd: &str, daemon: &Daemon) -> Vec<DaemonFrame> {
        let wanted: Vec<_> = {
            let wanted = self.wanted();
            let terminals = wanted.terminals.iter();
            let concerned = terminals.filter(|one| {
                let folder = one.filter.cwd.as_deref();
                folder.is_none_or(|folder| is_within(folder, cwd))
            });
            concerned.cloned().collect()
        };
        self.lists_of_terminals(wanted, daemon).await
    }

    /// Every list of terminals, because one of them belongs to a script now.
    pub(super) async fn all_terminals(&self, daemon: &Daemon) -> Vec<DaemonFrame> {
        let wanted = self.wanted().terminals.clone();
        self.lists_of_terminals(wanted, daemon).await
    }

    /// The scripts of a workspace, for everybody who wants to know how they do.
    pub(super) async fn scripts(&self, workspace: &str, daemon: &Daemon) -> Vec<DaemonFrame> {
        let followers = self.followers(Event::ScriptStatusUpdate);
        let entry = match followers.is_empty() {
            true => None,
            false => daemon.workspaces.find(workspace).await,
        };
        let Some(entry) = entry else {
            return vec![];
        };
        let scripts = daemon.scripts.of(&entry.workspace).await;
        let scripts = describe::scripts(scripts);
        let update = |subscription_id| {
            let update = ScriptStatusUpdateMessage {
                r#type: Default::default(),
                payload: ScriptStatusUpdateMessagePayload {
                    subscription_id,
                    workspace_id: workspace.to_owned(),
                    scripts: scripts.clone(),
                },
            };
            session(SessionOutboundMessage::ScriptStatusUpdate(Box::new(update)))
        };
        followers.into_iter().map(update).collect()
    }

    async fn lists_of_terminals(
        &self,
        wanted: Vec<WantedTerminals>,
        daemon: &Daemon,
    ) -> Vec<DaemonFrame> {
        let mut messages = Vec::with_capacity(wanted.len());
        for one in wanted {
            let changed = lists::terminals_changed(daemon, one, None, self).await;
            messages.push(session(changed));
        }
        messages
    }

    /// An old client gets what a terminal shows only once.
    pub fn follow_terminal(&self, terminal: Id) -> Result<Seat, NoSlot> {
        let shown = &mut self.wanted().shown;
        if self.form.old.is_some() {
            shown.leave(|one| one.terminal == terminal);
        }
        let slot = shown.free().ok_or(NoSlot)?;
        let (seat, left) = oneshot::channel();
        let subscription = Uuid::new_v4().to_string();
        shown.streams.push(Stream {
            subscription: subscription.clone(),
            terminal: terminal.clone(),
            slot,
            _seat: seat,
        });
        Ok(Seat {
            subscription: self.form.old.is_none().then_some(subscription),
            terminal,
            slot,
            left,
        })
    }

    /// For old clients, which do not know the names of their subscriptions.
    pub fn leave_all_of(&self, terminal: &Id) {
        self.wanted().shown.leave(|one| one.terminal == *terminal);
    }

    /// Whether the client still wanted it.
    pub fn leave_terminal(&self, slot: Slot) -> bool {
        self.wanted().shown.leave(|one| one.slot == slot)
    }

    pub fn terminal_at(&self, slot: Slot) -> Option<Id> {
        let wanted = self.wanted();
        let mut streams = wanted.shown.streams.iter();
        let stream = streams.find(|one| one.slot == slot)?;
        Some(stream.terminal.clone())
    }

    /// How many lists of terminals the client follows, and how many terminals it shows.
    pub fn followed_terminals(&self) -> (usize, usize) {
        let wanted = self.wanted();
        (wanted.terminals.len(), wanted.shown.count())
    }

    /// How many bytes wait for the client.
    pub fn waiting(&self) -> usize {
        self.waiting.load(Ordering::Relaxed)
    }

    /// Nothing goes out when the client has left.
    pub fn terminal_frame(&self, slot: Slot, frame: Frame) {
        // Nobody can leave while this is held, so nothing comes after a client's goodbye.
        let wanted = self.wanted();
        if wanted.shown.streams.iter().all(|one| one.slot != slot) {
            return;
        }
        let frame = frame.write(slot);
        let size = frame.len();
        let Some(frame) = Waiting::new(frame, size, &self.waiting) else {
            return self.behind.notify_one();
        };
        let sent = self.queue.try_send(Outgoing::Frame(frame));
        if matches!(sent, Err(mpsc::error::TrySendError::Full(_))) {
            self.behind.notify_one();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_free_slot_is_not_used_again_at_once() {
        let mut shown = Shown::default();
        let mut fill = |count: usize| {
            let mut slots = vec![];
            for _ in 0..count {
                let Some(slot) = shown.free() else { break };
                shown.streams.push(Stream {
                    subscription: String::new(),
                    terminal: Id::new("t"),
                    slot,
                    _seat: oneshot::channel().0,
                });
                slots.push(slot.0);
            }
            if count == 3 {
                shown.leave(|one| one.slot == Slot(1));
            }
            slots
        };
        assert_eq!(fill(3), [0, 1, 2]);
        assert_eq!(fill(1), [3]);
        let rest = fill(300);
        assert_eq!(rest.len(), 253);
        assert_eq!(rest.last(), Some(&1));
    }
}
