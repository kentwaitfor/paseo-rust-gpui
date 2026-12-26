//! The clients that are connected, to decide which of them notifies the user.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use paseo_core::agents::notices::{self, Presence, Recipient, Subject};
use uuid::Uuid;

use super::outbox::{Looks, Outbox};
use crate::terminals::Places;
use crate::updates::{Notice, TerminalNotice, Told};

#[derive(Default)]
pub struct Screens {
    /// Every open connection, the oldest first.
    open: Arc<Mutex<Vec<Outbox>>>,
    /// The last unread result of each agent that the user was notified of, by its time.
    heard: Mutex<HashMap<String, String>>,
}

/// A connection counts until this is dropped.
pub struct Screen {
    id: Uuid,
    all: Arc<Mutex<Vec<Outbox>>>,
}

impl Screens {
    pub fn open(&self, outbox: &Outbox) -> Screen {
        lock(&self.open).push(outbox.clone());
        Screen {
            id: outbox.id,
            all: Arc::clone(&self.open),
        }
    }

    /// What all clients show together.
    pub fn looks(&self) -> Looks {
        let mut looks = Looks::default();
        for outbox in lock(&self.open).iter() {
            outbox.add_looks(&mut looks);
        }
        looks
    }

    /// Who tells the user, which is decided once.
    pub fn told(&self, notice: &Notice) -> Told {
        let subject = Subject::Agent(&notice.agent);
        *notice.told.get_or_init(|| {
            let mut heard = self.heard.lock().unwrap_or_else(PoisonError::into_inner);
            let since = notice.unread_since.as_ref();
            if since.is_some() && heard.get(&notice.agent) == since {
                return Told::Nobody;
            }
            let told = self.pick(subject, Outbox::presence);
            if let Some(since) = since.filter(|_| told != Told::Nobody) {
                heard.insert(notice.agent.clone(), since.clone());
            }
            told
        })
    }

    /// The same for a terminal.
    pub fn told_of_terminal(&self, notice: &TerminalNotice, places: &Places) -> Told {
        let subject = Subject::Terminal(notice.terminal.id.as_str());
        let presence = |outbox: &Outbox| outbox.presence_for(&notice.terminal, places);
        *notice.told.get_or_init(|| self.pick(subject, presence))
    }

    fn pick(&self, subject: Subject, presence: impl Fn(&Outbox) -> Option<Presence>) -> Told {
        let open = lock(&self.open);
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
