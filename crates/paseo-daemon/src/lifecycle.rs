//! What the two processes of the daemon say to each other, and how the worker ends.
//!
//! The supervisor writes to the worker's input, and the worker answers with lines on its output.
//! When the supervisor dies, even without warning, the system closes the input.

use std::io::{BufRead, Write};

use serde::{Deserialize, Serialize};
use tokio::sync::watch;

use crate::adapters::lock_file::Endpoints;

/// The line that asks the worker to end.
pub const STOP: &str = "stop";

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
        owner: String,
    },
    /// A client asked for a new worker.
    Restart,
    /// A client asked for the end of the whole daemon.
    Stop,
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

/// Becomes true once when the worker has to end.
#[derive(Clone)]
pub struct Stopping(watch::Sender<bool>);

impl Stopping {
    pub fn new() -> Self {
        Self(watch::Sender::new(false))
    }

    pub fn begin(&self) {
        self.0.send_replace(true);
    }

    /// Whoever holds this is waited for.
    pub fn follow(&self) -> watch::Receiver<bool> {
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
                if line == STOP {
                    stopping.begin();
                }
            }
            // The supervisor also took the log with it, so there is nobody left to tell. Its
            // successor needs the data folder at once.
            std::process::exit(0);
        });
    }
}

/// Completes when a stop begins.
pub async fn begun(mut stopping: watch::Receiver<bool>) {
    // An error means that nobody can ask for a stop any more, which ends the worker as well.
    let _ = stopping.wait_for(|stop| *stop).await;
}
