//! Shows a terminal to a client: first its screen, then what its program writes.

use std::collections::VecDeque;
use std::pin::pin;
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
    /// What came while the screen was on its way.
    later: VecDeque<Event>,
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
        later: VecDeque::new(),
        shown: Revision::default(),
        gather: Gather::default(),
        since_screen: 0,
    };
    let outbox = outbox.clone();
    tokio::spawn(async move {
        let error = tokio::select! {
            biased;
            _ = seat.left => return,
            () = outbox.gone() => return,
            ended = stream.run(&preamble) => ended.err(),
        };
        // The client can leave until here, and then it hears nothing.
        if !outbox.leave_terminal(stream.slot) {
            return;
        }
        let message = TerminalStreamExit {
            r#type: Default::default(),
            payload: TerminalStreamExitPayload {
                subscription_id: seat.subscription,
                terminal_id: stream.terminal.to_string(),
                error,
            },
        };
        let message = SessionOutboundMessage::TerminalStreamExit(Box::new(message));
        outbox.send(message).await;
    });
}

impl Stream {
    /// Returns when the terminal is gone, or why the client gets no more.
    async fn run(&mut self, preamble: &str) -> Result<(), String> {
        self.begin(preamble).await?;
        loop {
            let event = tokio::select! {
                event = next(&mut self.later, &mut self.events) => event,
                () = self.gather.rested() => {
                    let output = self.gather.take(Instant::now());
                    self.send(output).await?;
                    continue;
                }
            };
            match event {
                Event::Output(_, revision) if revision <= self.shown => {}
                Event::Output(text, _) => self.add(&text).await?,
                Event::Again(preamble) => {
                    self.flush();
                    self.begin(&preamble).await?;
                }
                Event::Ended => break,
            }
        }
        self.flush();
        Ok(())
    }

    async fn begin(&mut self, preamble: &str) -> Result<(), String> {
        match self.restore.first {
            First::Screen(history) => self.screen(history, vec![]).await,
            First::Nothing => self.add(preamble).await,
        }
    }

    fn flush(&mut self) {
        if let Some(rest) = self.gather.take(Instant::now()) {
            self.outbox.terminal_frame(self.slot, Frame::Output(&rest));
        }
    }

    async fn add(&mut self, text: &str) -> Result<(), String> {
        let output = self.gather.add(text.as_bytes(), Instant::now());
        self.send(output).await
    }

    async fn send(&mut self, output: Option<Vec<u8>>) -> Result<(), String> {
        let Some(output) = output else { return Ok(()) };
        self.since_screen += output.len();
        if self.since_screen > WORTH_A_SCREEN && self.outbox.waiting() > BEHIND {
            return self.screen(Some(self.restore.later), output).await;
        }
        let output = Frame::Output(&output);
        self.outbox.terminal_frame(self.slot, output);
        Ok(())
    }

    /// Sends the screen, which has the output of `instead_of` too.
    async fn screen(
        &mut self,
        mut history: Option<usize>,
        instead_of: Vec<u8>,
    ) -> Result<(), String> {
        loop {
            let daemon = Arc::clone(&self.daemon);
            let terminal = self.terminal.clone();
            let mut cut = pin!(daemon.terminals.cut(&terminal, history));
            let cut = loop {
                tokio::select! {
                    biased;
                    cut = &mut cut => break cut,
                    event = self.events.recv() => {
                        if self.keep(event.unwrap_or(Event::Ended))? {
                            // Nothing follows, so only the screen is left.
                            break cut.await;
                        }
                    }
                }
            };
            // What follows waits a little, so that it does not come right behind the screen.
            let now = Instant::now();
            self.gather.rest(now);
            let error = match cut {
                Ok(Some(cut)) => {
                    self.replay(&cut.saved);
                    self.shown = cut.revision;
                    self.since_screen = 0;
                    self.gather.add(cut.saved.preamble.as_bytes(), now);
                    return Ok(());
                }
                Ok(None) => {
                    // The terminal has just ended. This goes out with the rest of the output.
                    self.gather.add(&instead_of, now);
                    return Ok(());
                }
                Err(error) => error,
            };
            tracing::warn!(%error, terminal = %self.terminal, "a client does not get the screen");
            let is_over = |event: &Event| matches!(event, Event::Ended);
            if !self.later.iter().any(is_over) {
                // Old clients take the end of a stream for the end of the terminal, so theirs goes
                // on. The worker says when the screen can be had again.
                if self.outbox.form.old.is_none() {
                    return Err(error.to_string());
                }
                while !self.later.iter().any(|one| matches!(one, Event::Again(_))) {
                    let event = self.events.recv().await;
                    if self.keep(event.unwrap_or(Event::Ended))? {
                        break;
                    }
                }
            }
            if self.later.iter().any(is_over) {
                self.gather.add(&instead_of, now);
                return Ok(());
            }
            self.later.retain(|one| !matches!(one, Event::Again(_)));
            history = match self.restore.first {
                First::Screen(history) => history,
                First::Nothing => return Ok(()),
            };
        }
    }

    /// Keeps something for after the screen. `true` if nothing follows.
    fn keep(&mut self, event: Event) -> Result<bool, String> {
        let is_over = matches!(event, Event::Ended);
        self.later.push_back(event);
        let output = self.later.iter().map(|event| match event {
            Event::Output(text, _) => text.len(),
            Event::Again(_) | Event::Ended => 0,
        });
        if output.sum::<usize>() > BEHIND {
            return Err("Terminal replay live tail exceeded the buffer; attach again".into());
        }
        Ok(is_over)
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

/// What was kept comes first.
async fn next(later: &mut VecDeque<Event>, events: &mut mpsc::UnboundedReceiver<Event>) -> Event {
    match later.pop_front() {
        Some(event) => event,
        None => events.recv().await.unwrap_or(Event::Ended),
    }
}

#[cfg(test)]
mod tests;
