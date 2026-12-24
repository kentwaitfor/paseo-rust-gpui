//! The clients that are connected, to decide which of them notifies the user.

use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use paseo_core::agents::notices;
use uuid::Uuid;

use super::outbox::Outbox;
use crate::updates::Notice;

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

    /// The connection that notifies the user, which is decided once.
    pub fn notifies(&self, notice: &Notice) -> Option<Uuid> {
        *notice.notifies.get_or_init(|| {
            let open = lock(&self.0);
            let presences: Vec<_> = open.iter().map(Outbox::presence).collect();
            let presences = presences.iter().map(Option::as_ref);
            let now = jiff::Timestamp::now().as_millisecond();
            let index = notices::recipient(presences, &notice.agent, now)?;
            open.get(index).map(|outbox| outbox.id)
        })
    }
}

impl Drop for Screen {
    fn drop(&mut self) {
        lock(&self.all).retain(|outbox| outbox.id != self.id);
    }
}

fn lock(all: &Mutex<Vec<Outbox>>) -> MutexGuard<'_, Vec<Outbox>> {
    // Every change is a single step, so the list is whole after a panic.
    all.lock().unwrap_or_else(PoisonError::into_inner)
}
