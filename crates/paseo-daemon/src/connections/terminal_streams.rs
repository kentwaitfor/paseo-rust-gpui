//! Shows a terminal to a client: first its screen, then what its program writes.

use std::sync::Arc;

use paseo_protocol::{
    SessionOutboundMessage, SubscribeTerminalRequestRestore as Asked,
    SubscribeTerminalRequestRestoreMode as Mode, TerminalStreamExit, TerminalStreamExitPayload,
};
use paseo_screen::Saved;
use paseo_terminals::{Id, Revision};
use tokio::sync::{mpsc, oneshot};
use tokio::time::Instant;

use super::Daemon;
use super::outbox::Outbox;
use crate::terminals::Event;

mod frames;
mod gather;

pub use frames::{Frame, Received, Slot, read, size};
use gather::Gather;

/// A client that is behind gets the screen again instead of all output, but only when it would get
/// more than this,
const WORTH_A_SCREEN: usize = 256 * 1024;
/// and when this much waits for it already.
const BEHIND: usize = 4 * 1024 * 1024;
/// A piece of a screen.
const PIECE: usize = 64 * 1024;

const SOME_HISTORY: usize = 200;
/// The most for a client that was behind, or that takes the screen in one piece.
const MOST_HISTORY: usize = 500;

/// What a client gets first.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum First {
    /// Only what brings its keyboard up to date.
    Nothing,
    /// The screen, with at most this many lines of the history.
    Screen(Option<usize>),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Restore {
    first: First,
    /// How much history the client gets after it was behind.
    later: usize,
}

impl Restore {
    fn new(asked: Option<&Asked>, in_pieces: bool) -> Self {
        let lines = asked.and_then(|asked| asked.scrollback_lines);
        let lines = lines.map(|lines| usize::try_from(lines).unwrap_or(0));
        let first = match asked.map(|asked| &asked.mode) {
            None => First::Screen(None),
            Some(Mode::Live) => First::Nothing,
            Some(Mode::FullSnapshot) => First::Screen(lines.filter(|_| in_pieces)),
            Some(Mode::VisibleSnapshot) => {
                let lines = lines.unwrap_or(SOME_HISTORY);
                First::Screen(Some(match in_pieces {
                    true => lines,
                    false => lines.min(MOST_HISTORY),
                }))
            }
        };
        Self {
            first,
            later: lines.map_or(MOST_HISTORY, |lines| lines.min(MOST_HISTORY)),
        }
    }
}

/// A client's place in front of a terminal.
pub struct Seat {
    /// `None` for old clients, which know their streams by the terminal.
    pub subscription: Option<String>,
    pub terminal: Id,
    pub slot: Slot,
    /// Ends when the client wants no more.
    pub left: oneshot::Receiver<()>,
}

struct Stream {
    daemon: Arc<Daemon>,
    outbox: Outbox,
    slot: Slot,
    terminal: Id,
    restore: Restore,
    events: mpsc::UnboundedReceiver<Event>,
    /// The client's screen has everything up to here.
    shown: Revision,
    gather: Gather,
    /// How many bytes went out since the client got the screen.
    since_screen: usize,
}

/// Shows the terminal until it ends or the client leaves.
pub fn show(
    daemon: &Arc<Daemon>,
    outbox: &Outbox,
    seat: Seat,
    asked: Option<&Asked>,
    (events, preamble): (mpsc::UnboundedReceiver<Event>, String),
) {
    let mut stream = Stream {
        daemon: Arc::clone(daemon),
        outbox: outbox.clone(),
        slot: seat.slot,
        terminal: seat.terminal,
        restore: Restore::new(asked, outbox.form.replays),
        events,
        shown: Revision::default(),
        gather: Gather::default(),
        since_screen: 0,
    };
    let outbox = outbox.clone();
    tokio::spawn(async move {
        tokio::select! {
            biased;
            _ = seat.left => return,
            () = outbox.gone() => return,
            () = stream.run(&preamble) => {}
        }
        // The client can leave until here, and then it hears nothing.
        if !outbox.leave_terminal(stream.slot) {
            return;
        }
        let message = TerminalStreamExit {
            r#type: Default::default(),
            payload: TerminalStreamExitPayload {
                subscription_id: seat.subscription,
                terminal_id: stream.terminal.to_string(),
                error: None,
            },
        };
        let message = SessionOutboundMessage::TerminalStreamExit(Box::new(message));
        outbox.send(message).await;
    });
}

impl Stream {
    /// Returns when the terminal is gone.
    async fn run(&mut self, preamble: &str) {
        match self.restore.first {
            First::Screen(history) => self.screen(history, &[]),
            First::Nothing => self.add(preamble),
        }
        loop {
            tokio::select! {
                event = self.events.recv() => match event {
                    Some(Event::Output(_, revision)) if revision <= self.shown => {}
                    Some(Event::Output(text, _)) => self.add(&text),
                    Some(Event::Ended) | None => break,
                },
                () = self.gather.rested() => {
                    let output = self.gather.take(Instant::now());
                    self.send(output);
                }
            }
        }
        if let Some(rest) = self.gather.take(Instant::now()) {
            self.outbox.terminal_frame(self.slot, Frame::Output(&rest));
        }
    }

    fn add(&mut self, text: &str) {
        let output = self.gather.add(text.as_bytes(), Instant::now());
        self.send(output);
    }

    fn send(&mut self, output: Option<Vec<u8>>) {
        let Some(output) = output else { return };
        self.since_screen += output.len();
        if self.since_screen > WORTH_A_SCREEN && self.outbox.waiting() > BEHIND {
            self.screen(Some(self.restore.later), &output);
        } else {
            let output = Frame::Output(&output);
            self.outbox.terminal_frame(self.slot, output);
        }
    }

    /// Sends the screen, which has the output of `instead_of` too.
    fn screen(&mut self, history: Option<usize>, instead_of: &[u8]) {
        let now = Instant::now();
        // What follows waits a little, so that it does not come right behind the screen.
        self.gather.rest(now);
        let Some(cut) = self.daemon.terminals.cut(&self.terminal, history) else {
            // The terminal has just ended. This goes out with the rest of the output.
            self.gather.add(instead_of, now);
            return;
        };
        self.replay(&cut.saved);
        self.shown = cut.revision;
        self.since_screen = 0;
        self.gather.add(cut.saved.preamble.as_bytes(), now);
    }

    fn replay(&self, saved: &Saved) {
        let send = |frame| self.outbox.terminal_frame(self.slot, frame);
        let output = saved.output.as_bytes();
        if !self.outbox.form.replays {
            return send(Frame::Restore(output));
        }
        send(Frame::ReplayBegin {
            size: saved.size,
            history: saved.history,
        });
        for piece in output.chunks(PIECE) {
            send(Frame::ReplayData(piece));
        }
        send(Frame::ReplayEnd);
    }
}

#[cfg(test)]
mod tests;
