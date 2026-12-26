//! The last update of each provider's program since the daemon started, and who hears about it.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use paseo_core::program_updates::{Operation, Outcome, Piece, ProgramUpdate};
use tokio::sync::watch;
use uuid::Uuid;

use crate::agents::now;
use crate::providers::Provider;
use crate::updates::{Update, Updates};

/// What clients hear that follow the updates of a provider.
#[derive(Debug, Clone, PartialEq)]
pub struct UpdateNews {
    pub provider: String,
    /// Later news have a higher number.
    pub number: u64,
    pub what: Told,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Told {
    /// It started, wrote something or ended.
    Came {
        operation: Operation,
        wrote: Option<Piece>,
    },
    /// The failed update with this id is forgotten.
    Cleared(String),
}

/// What came of the wish to update a program.
pub enum Started {
    New(ProgramUpdate),
    /// It runs already, so nothing new begins.
    Already(ProgramUpdate),
}

pub struct ProgramUpdates {
    updates: Arc<Updates>,
    known: Mutex<Known>,
    is_stopping: watch::Sender<bool>,
    /// How many updaters run.
    running: watch::Sender<usize>,
}

#[derive(Default)]
struct Known {
    /// The number of the last news.
    count: u64,
    /// By provider.
    last: HashMap<String, ProgramUpdate>,
}

impl ProgramUpdates {
    pub fn new(updates: Arc<Updates>) -> Self {
        Self {
            updates,
            known: Mutex::default(),
            is_stopping: watch::Sender::new(false),
            running: watch::Sender::new(0),
        }
    }

    fn known(&self) -> MutexGuard<'_, Known> {
        // Every change is a single step, so what is inside is whole after a panic.
        self.known.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Whoever holds what is known tells the news in order.
    fn tell(&self, known: &mut Known, provider: &str, what: Told) {
        known.count += 1;
        self.updates.publish(Update::Program(Box::new(UpdateNews {
            provider: provider.into(),
            number: known.count,
            what,
        })));
    }

    /// The last update, and the number of the last news.
    pub fn of(&self, provider: &str) -> (Option<ProgramUpdate>, u64) {
        let known = self.known();
        (known.last.get(provider).cloned(), known.count)
    }

    /// Notes a new update, unless one is running.
    pub fn start(&self, provider: &str) -> Started {
        let mut known = self.known();
        if let Some(running) = known.last.get(provider).filter(|last| last.is_running()) {
            return Started::Already(running.clone());
        }
        let update = ProgramUpdate::start(Uuid::new_v4().to_string(), now());
        known.last.insert(provider.into(), update.clone());
        let what = Told::Came {
            operation: update.operation.clone(),
            wrote: None,
        };
        self.tell(&mut known, provider, what);
        Started::New(update)
    }

    /// Runs the provider's updater. [`Self::end`] has to follow.
    pub async fn run(&self, id: &str, provider: &dyn Provider) -> Outcome {
        let Some(updater) = provider.updater() else {
            return Outcome::Failed(cannot_update(id));
        };
        self.running.send_modify(|count| *count += 1);
        let mut stopping = self.is_stopping.subscribe();
        let stop = Box::pin(async move {
            // The sender lives as long as this.
            let _ = stopping.wait_for(|stops| *stops).await;
        });
        let report = |piece| self.wrote(id, piece);
        let ended = updater.update(&report, stop).await;
        self.running.send_modify(|count| *count -= 1);
        ended.unwrap_or_else(|error| {
            tracing::warn!(provider = id, %error, "a provider's update failed");
            Outcome::Failed(error.to_string())
        })
    }

    fn wrote(&self, provider: &str, piece: Piece) {
        let mut known = self.known();
        let Some(update) = known.last.get_mut(provider) else {
            return;
        };
        let what = Told::Came {
            wrote: Some(update.add(piece)),
            operation: update.operation.clone(),
        };
        self.tell(&mut known, provider, what);
    }

    pub fn end(&self, provider: &str, outcome: Outcome) {
        let mut known = self.known();
        let Some(update) = known.last.get_mut(provider) else {
            return;
        };
        update.end(outcome, now());
        let what = Told::Came {
            operation: update.operation.clone(),
            wrote: None,
        };
        self.tell(&mut known, provider, what);
    }

    /// The user looks again, so an update that failed does not count any more.
    pub fn forget_failed(&self, provider: &str) {
        let mut known = self.known();
        if known
            .last
            .get(provider)
            .is_some_and(ProgramUpdate::has_failed)
            && let Some(failed) = known.last.remove(provider)
        {
            let what = Told::Cleared(failed.operation.id);
            self.tell(&mut known, provider, what);
        }
    }

    /// Asks the updaters to end, and waits until they were asked.
    pub async fn stop(&self) {
        self.is_stopping.send_replace(true);
        // The sender lives as long as this.
        let _ = self.running.subscribe().wait_for(|count| *count == 0).await;
    }
}

pub fn cannot_update(provider: &str) -> String {
    format!("Provider {provider} cannot update itself")
}
