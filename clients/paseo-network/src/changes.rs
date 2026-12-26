//! What changed in the folders that somebody looks at, for an app.

use std::collections::HashMap;

use paseo_changes::{Checkout, Diff, WatchId, Wish};
use paseo_client::Connection;
use paseo_client::checkouts::{Checkouts, Part};
use paseo_client::connection::Effect;
use paseo_client::time::Moment;
use tokio::sync::mpsc::WeakUnboundedSender;
use tokio::sync::watch;

use crate::client::{Client, Order, Ticket};

/// A view of what changed. The client keeps it up to date until this is dropped, over all
/// connections to come.
pub struct Changes {
    shown: watch::Receiver<Diff>,
    wishes: ChangesWishes,
}

/// Tells a view what to show, also while somebody waits for its [`Changes`].
#[derive(Clone)]
pub struct ChangesWishes {
    ticket: Ticket,
    orders: WeakUnboundedSender<Order>,
}

impl Client {
    pub fn changes(&self, wish: Wish) -> Changes {
        let (shows, shown) = watch::channel(Diff::default());
        let ticket = Ticket::new_v4();
        let _ = self.orders.send(Order::WatchChanges(ticket, wish, shows));
        Changes {
            shown,
            wishes: ChangesWishes {
                ticket,
                orders: self.orders.downgrade(),
            },
        }
    }
}

impl Changes {
    /// Shows something else in this view.
    pub fn set(&self, wish: Wish) {
        self.wishes.set(wish);
    }

    pub fn wishes(&self) -> ChangesWishes {
        self.wishes.clone()
    }

    pub fn shown(&self) -> Diff {
        self.shown.borrow().clone()
    }

    /// Waits until there is something else to see. `None` if the client is closed.
    pub async fn changed(&mut self) -> Option<Diff> {
        self.shown.changed().await.ok()?;
        Some(self.shown.borrow_and_update().clone())
    }
}

impl ChangesWishes {
    /// Nothing happens once the view is gone.
    pub fn set(&self, wish: Wish) {
        self.order(Order::SetChanges(self.ticket, wish));
    }

    fn order(&self, order: Order) {
        if let Some(orders) = self.orders.upgrade() {
            let _ = orders.send(order);
        }
    }
}

impl Drop for Changes {
    fn drop(&mut self) {
        let wishes = &self.wishes;
        wishes.order(Order::UnwatchChanges(wishes.ticket));
    }
}

/// All views of a client.
#[derive(Default)]
pub(crate) struct Views {
    changes: paseo_changes::Changes,
    open: HashMap<Ticket, View>,
}

struct View {
    id: WatchId,
    folder: String,
    shows: watch::Sender<Diff>,
}

/// What the views need to act.
pub(crate) struct Beside<'a> {
    pub now: Moment,
    pub connection: &'a mut Connection,
    /// Tells which bases there are to compare with.
    pub checkouts: &'a mut Checkouts,
}

impl Views {
    pub fn watch(
        &mut self,
        beside: &mut Beside<'_>,
        ticket: Ticket,
        wish: Wish,
        shows: watch::Sender<Diff>,
    ) {
        let folder = wish.folder.clone();
        beside.watch(&folder);
        let id = self.changes.watch(beside.now, beside.connection, wish);
        self.open.insert(ticket, View { id, folder, shows });
        self.follow_checkouts(beside);
    }

    pub fn set(&mut self, beside: &mut Beside<'_>, ticket: Ticket, wish: Wish) {
        let Some(view) = self.open.get_mut(&ticket) else {
            return;
        };
        if view.folder != wish.folder {
            beside.watch(&wish.folder);
            beside.unwatch(&view.folder);
            view.folder.clone_from(&wish.folder);
        }
        self.changes
            .set(beside.now, beside.connection, view.id, wish);
        self.follow_checkouts(beside);
    }

    pub fn unwatch(&mut self, beside: &mut Beside<'_>, ticket: Ticket) {
        if let Some(view) = self.open.remove(&ticket) {
            self.changes.unwatch(beside.now, beside.connection, view.id);
            beside.unwatch(&view.folder);
        }
    }

    /// Hears what is new about the folders.
    pub fn follow_checkouts(&mut self, beside: &mut Beside<'_>) {
        for view in self.open.values() {
            let known = beside.checkouts.shown().get(&view.folder);
            if let Some(status) = known.and_then(|known| known.status.value.as_deref()) {
                self.changes.set_checkout(
                    beside.now,
                    beside.connection,
                    &view.folder,
                    Checkout::from(status),
                );
            }
        }
    }

    pub fn hear(
        &mut self,
        now: Moment,
        connection: &mut Connection,
        effect: Effect,
    ) -> Option<Effect> {
        self.changes.hear(now, connection, effect)
    }

    pub fn publish(&mut self, connection: &Connection) {
        if !self.changes.take_changed() {
            return;
        }
        for view in self.open.values() {
            let diff = self.changes.shown(connection, view.id);
            view.shows.send_if_modified(|shown| {
                let is_new = *shown != diff;
                *shown = diff;
                is_new
            });
        }
    }
}

impl Beside<'_> {
    fn watch(&mut self, folder: &str) {
        self.checkouts
            .watch(self.now, self.connection, folder, Part::Status);
    }

    fn unwatch(&mut self, folder: &str) {
        self.checkouts.unwatch(self.now, folder, Part::Status);
    }
}
