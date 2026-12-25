//! The clients that are connected, to decide which of them notifies the user.

use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use paseo_core::agents::notices::{self, Presence, Recipient, Subject};
use uuid::Uuid;

use super::outbox::{Looks, Outbox};
use crate::terminals::Places;
use crate::updates::{Notice, TerminalNotice, Told};

/// Every open connection, the oldest first.
#[derive(Default)]
pub struct Screens(Arc<Mutex<Vec<Outbox>>>);

/// A connection counts until this is dropped.
pub struct Screen {
    id: Uuid,
    all: Arc<Mutex<Vec<Outbox>>>,
}

impl Screens {
    pub fn open(&self, outbox: &Outbox) -> Screen {
        lock(&self.0).push(outbox.clone());
        Screen {
            id: outbox.id,
            all: Arc::clone(&self.0),
        }
    }

    /// What all clients show together.
    pub fn looks(&self) -> Looks {
        let mut looks = Looks::default();
        for outbox in lock(&self.0).iter() {
            outbox.add_looks(&mut looks);
        }
        looks
    }

    /// Who tells the user, which is decided once.
    pub fn told(&self, notice: &Notice) -> Told {
        let subject = Subject::Agent(&notice.agent);
        let pick = || self.pick(subject, Outbox::presence);
        *notice.told.get_or_init(pick)
    }

    /// The same for a terminal.
    pub fn told_of_terminal(&self, notice: &TerminalNotice, places: &Places) -> Told {
        let subject = Subject::Terminal(notice.terminal.id.as_str());
        let presence = |outbox: &Outbox| outbox.presence_for(&notice.terminal, places);
        *notice.told.get_or_init(|| self.pick(subject, presence))
    }

    fn pick(&self, subject: Subject, presence: impl Fn(&Outbox) -> Option<Presence>) -> Told {
        let open = lock(&self.0);
        let presences: Vec<_> = open.iter().map(presence).collect();
        let presences = presences.iter().map(Option::as_ref);
        let now = jiff::Timestamp::now().as_millisecond();
        match notices::recipient(presences, subject, now) {
            Recipient::Nobody => Told::Nobody,
            Recipient::Away => Told::Phones,
            // It is one of those that were just given.
            Recipient::Client(index) => open
                .get(index)
                .map_or(Told::Nobody, |outbox| Told::Client(outbox.id)),
        }
    }
}

impl Drop for Screen {
    fn drop(&mut self) {
        let mut all = lock(&self.all);
        let index = all.iter().position(|outbox| outbox.id == self.id);
        let gone = index.map(|index| all.remove(index));
        drop(all);
        if let Some(gone) = gone {
            gone.looks_elsewhere();
        }
    }
}

fn lock(all: &Mutex<Vec<Outbox>>) -> MutexGuard<'_, Vec<Outbox>> {
    // Every change is a single step, so the list is whole after a panic.
    all.lock().unwrap_or_else(PoisonError::into_inner)
}
