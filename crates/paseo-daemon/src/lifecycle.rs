//! What the two processes of the daemon say to each other, and how the worker ends.
//!
//! The supervisor writes to the worker's input, and the worker answers with lines on its output.
//! When the supervisor dies, even without warning, the system closes the input.

use std::io::{BufRead, Write};

use serde::{Deserialize, Serialize};
use tokio::sync::watch;

use crate::adapters::lock_file::Endpoints;

/// What happens to the terminals when the worker ends.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum TerminalFate {
    /// They end too.
    End,
    /// They wait for the next daemon.
    Stay,
}

impl TerminalFate {
    pub fn stay(self) -> bool {
        self == Self::Stay
    }

    /// The line that asks the worker to end.
    pub fn stop(self) -> &'static str {
        match self {
            Self::End => "stop",
            Self::Stay => "stop, but keep the terminals",
        }
    }
}

/// What the worker tells the supervisor.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(
    tag = "type",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum Notice {
    Ready {
        listen: String,
        server_id: String,
        /// `None` if the user's own socket could not be opened.
        owner: Option<String>,
    },
    /// A client asked for a new worker. The reason is for the log.
    Restart {
        terminals: TerminalFate,
        reason: String,
    },
    /// A client asked for the end of the whole daemon.
    Stop {
        terminals: TerminalFate,
        reason: String,
    },
}

impl Notice {
    pub fn ready(at: Endpoints) -> Self {
        Self::Ready {
            listen: at.listen,
            server_id: at.server_id,
            owner: at.owner,
        }
    }

    /// Tells the supervisor. If it is gone, this process is about to end anyway.
    pub fn send(&self) {
        if let Ok(line) = serde_json::to_string(self) {
            let _ = writeln!(std::io::stdout(), "{line}");
        }
    }
}

/// Is set once when the worker has to end.
#[derive(Clone)]
pub struct Stopping(watch::Sender<Option<TerminalFate>>);

impl Stopping {
    pub fn new() -> Self {
        Self(watch::Sender::new(None))
    }

    /// Only the first one counts.
    pub fn begin(&self, terminals: TerminalFate) {
        self.0.send_if_modified(|stop| {
            let is_first = stop.is_none();
            stop.get_or_insert(terminals);
            is_first
        });
    }

    /// They end if nobody said otherwise.
    pub fn terminals(&self) -> TerminalFate {
        self.0.borrow().unwrap_or(TerminalFate::End)
    }

    /// Whoever holds this is waited for.
    pub fn follow(&self) -> watch::Receiver<Option<TerminalFate>> {
        self.0.subscribe()
    }

    /// Waits until all that followed are done.
    pub async fn all_done(&self) {
        self.0.closed().await;
    }

    /// Listens to the supervisor, on a thread of its own because the system has no other way to
    /// read this input.
    pub fn obey_supervisor(&self) {
        let stopping = self.clone();
        std::thread::spawn(move || {
            for line in std::io::stdin().lock().lines().map_while(Result::ok) {
                let fates = [TerminalFate::End, TerminalFate::Stay];
                if let Some(fate) = fates.into_iter().find(|fate| fate.stop() == line) {
                    stopping.begin(fate);
                }
            }
            // The terminals stay for the next daemon. The supervisor also took the log with it, so there is nobody left to tell. Its
            // successor needs the data folder at once.
            std::process::exit(0);
        });
    }
}

/// Completes when a stop begins.
pub async fn begun(mut stopping: watch::Receiver<Option<TerminalFate>>) {
    // An error means that nobody can ask for a stop any more, which ends the worker as well.
    let _ = stopping.wait_for(Option::is_some).await;
}
