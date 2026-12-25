//! Keeps what somebody looks at up to date.
//!
//! What a comparison showed is kept, so that going back to it needs no loading.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use paseo_client::connection::{Effect, SubscriptionId};
use paseo_client::time::Moment;
use paseo_client::{Connection, State};
use paseo_content::diff::File;
use paseo_protocol::{DiffErrorCode, SessionOutboundMessage};

use crate::checkout::{self, Checkout, Git};
use crate::comparison::{Compared, Comparison, Way};
use crate::frames;
use crate::older;
use crate::revision::{Revisions, Told};
use crate::tree::Tree;

/// Names one view of changes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct WatchId(u64);

/// What a view wants to show.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Wish {
    pub folder: String,
    pub comparison: Comparison,
    pub ignores_spaces: bool,
    /// Somebody can see it. Otherwise it keeps what it had.
    pub is_active: bool,
}

/// What there is to see.
#[derive(Debug, Clone, PartialEq)]
pub enum Diff {
    /// With the files for the tree, once they are known. Nothing is known yet of their lines.
    Loading(Vec<Arc<File>>),
    /// In the order of the tree.
    Files {
        files: Vec<Arc<File>>,
        /// There is more than the daemon sends.
        is_too_large: bool,
    },
    Failed(Problem),
}

impl Default for Diff {
    fn default() -> Self {
        Self::Loading(vec![])
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Problem {
    pub code: DiffErrorCode,
    pub message: String,
}

impl Problem {
    pub(crate) fn new(code: DiffErrorCode, message: &str) -> Self {
        Self {
            code,
            message: message.to_owned(),
        }
    }
}

/// Hand every effect of the connection to [`Changes::hear`].
#[derive(Default)]
pub struct Changes {
    next: u64,
    watches: HashMap<WatchId, Wish>,
    /// What is known of the folders.
    checkouts: HashMap<String, Checkout>,
    known: HashMap<Compared, Diff>,
    asked: HashMap<Compared, Asked>,
    /// Of the last connection.
    can: Can,
    changed: bool,
}

/// What the daemon can do.
#[derive(Debug, Clone, Copy, Default)]
struct Can {
    frames: bool,
    compare_all: bool,
}

impl Can {
    fn of(connection: &Connection) -> Self {
        let can = |feature| {
            connection
                .server()
                .is_some_and(|server| server.can(feature))
        };
        Self {
            frames: can("diffSubscription"),
            compare_all: can("checkoutDiffAll"),
        }
    }

    const fn way(self) -> Way {
        if self.frames {
            Way::Frames
        } else {
            Way::Messages
        }
    }
}

/// A comparison that the daemon keeps up to date.
#[derive(Debug)]
struct Asked {
    /// None after it failed. It is asked for again in the next connection.
    subscription: Option<SubscriptionId>,
    way: Way,
    slot: Option<u8>,
    revisions: Revisions,
}

impl Changes {
    pub fn watch(&mut self, now: Moment, connection: &mut Connection, wish: Wish) -> WatchId {
        let id = WatchId(self.next);
        self.next += 1;
        self.set(now, connection, id, wish);
        id
    }

    /// Shows something else in a view.
    pub fn set(&mut self, now: Moment, connection: &mut Connection, id: WatchId, wish: Wish) {
        self.watches.insert(id, wish);
        self.changed = true;
        self.reconcile(now, connection);
    }

    pub fn unwatch(&mut self, now: Moment, connection: &mut Connection, id: WatchId) {
        self.watches.remove(&id);
        self.reconcile(now, connection);
    }

    /// True once after something is there to see that was not there before.
    pub fn take_changed(&mut self) -> bool {
        std::mem::take(&mut self.changed)
    }

    pub fn watched(&self) -> impl Iterator<Item = WatchId> {
        self.watches.keys().copied()
    }

    /// Which bases there are to compare with. Without this for a folder, its changes only load.
    pub fn set_checkout(
        &mut self,
        now: Moment,
        connection: &mut Connection,
        folder: &str,
        checkout: Checkout,
    ) {
        let folder = checkout::normal(folder).to_owned();
        if self.checkouts.get(&folder) != Some(&checkout) {
            self.checkouts.insert(folder, checkout);
            self.changed = true;
            self.reconcile(now, connection);
        }
    }

    pub fn shown(&self, connection: &Connection, id: WatchId) -> Diff {
        let Some(wish) = self.watches.get(&id) else {
            return Diff::default();
        };
        let compared = self.compared(wish);
        // A missing base says nothing about a folder that nobody asks about.
        let is_followed = wish.is_active && self.is_in_git(wish);
        let problem = compared
            .problem(self.can.compare_all)
            .filter(|problem| is_followed || problem.code != DiffErrorCode::INVALIDCOMPARE)
            .filter(|_| connection.state() == &State::Connected);
        match problem {
            Some(problem) => Diff::Failed(problem),
            None => self.known.get(&compared).cloned().unwrap_or_default(),
        }
    }

    /// Takes what is for the changes, and gives back everything else.
    pub fn hear(
        &mut self,
        now: Moment,
        connection: &mut Connection,
        effect: Effect,
    ) -> Option<Effect> {
        match effect {
            Effect::State(ref state) => {
                if *state == State::Connected {
                    self.can = Can::of(connection);
                } else {
                    self.disconnected();
                }
                self.changed |= !self.watches.is_empty();
                self.reconcile(now, connection);
                Some(effect)
            }
            Effect::Bytes(bytes) => {
                let slot = frames::slot(&bytes);
                if slot.is_none() {
                    return Some(Effect::Bytes(bytes));
                }
                let mut asked = self.asked.iter_mut();
                if let Some((compared, asked)) = asked.find(|(_, asked)| asked.slot == slot) {
                    let compared = compared.clone();
                    match asked.revisions.receive(&bytes) {
                        Ok(Some(told)) => self.tell(&compared, told),
                        Ok(None) => {}
                        Err(broken) => {
                            let message = broken.to_string();
                            self.fail(now, connection, &compared, &message);
                        }
                    }
                }
                None
            }
            Effect::Snapshot(id, message) => {
                let Some(compared) = self.find(id) else {
                    return Some(Effect::Snapshot(id, message));
                };
                if let SessionOutboundMessage::DiffSubscribeResponse(answer) = &*message {
                    if let Some(error) = &answer.payload.error {
                        let problem = Problem::new(error.code, &error.message);
                        self.tell(&compared, Told::Failed(problem));
                        self.drop_question(now, connection, &compared);
                    } else if let Some(asked) = self.asked.get_mut(&compared) {
                        asked.slot = u8::try_from(answer.payload.slot).ok();
                    }
                } else if let Some(told) = older::read(&message) {
                    self.tell(&compared, told);
                }
                None
            }
            Effect::Update(id, message) => {
                let Some(compared) = self.find(id) else {
                    return Some(Effect::Update(id, message));
                };
                if let Some(told) = older::read(&message) {
                    self.tell(&compared, told);
                }
                None
            }
            Effect::Refused(id, failure) => {
                let Some(compared) = self.find(id) else {
                    return Some(Effect::Refused(id, failure));
                };
                self.fail(now, connection, &compared, &failure.to_string());
                None
            }
            other => Some(other),
        }
    }

    fn find(&self, id: SubscriptionId) -> Option<Compared> {
        let mut asked = self.asked.iter();
        let found = asked.find(|(_, asked)| asked.subscription == Some(id));
        found.map(|(compared, _)| compared.clone())
    }

    /// The connection asks again by itself for what it still has, and then begins anew.
    fn disconnected(&mut self) {
        for asked in self.asked.values_mut() {
            asked.slot = None;
            asked.revisions = Revisions::default();
        }
        self.asked.retain(|_, asked| asked.subscription.is_some());
    }

    fn fail(
        &mut self,
        now: Moment,
        connection: &mut Connection,
        compared: &Compared,
        message: &str,
    ) {
        let problem = Problem::new(DiffErrorCode::UNKNOWN, message);
        self.tell(compared, Told::Failed(problem));
        self.drop_question(now, connection, compared);
    }

    fn drop_question(&mut self, now: Moment, connection: &mut Connection, compared: &Compared) {
        if let Some(asked) = self.asked.get_mut(compared) {
            asked.slot = None;
            if let Some(id) = asked.subscription.take() {
                connection.unsubscribe(now, id);
            }
        }
    }

    fn tell(&mut self, compared: &Compared, told: Told) {
        let old = self.known.get(compared);
        let diff = match told {
            Told::Expected(files) => {
                // What was there stays until there is something better.
                if old.is_some_and(|old| !matches!(old, Diff::Loading(_))) {
                    return;
                }
                Diff::Loading(ordered(files))
            }
            Told::Files {
                files,
                is_too_large,
            } => {
                let old = match old {
                    Some(Diff::Files { files, .. }) => &**files,
                    _ => &[],
                };
                let old: HashMap<_, _> = old.iter().map(|file| (&*file.path, file)).collect();
                let files = files.into_iter().map(|file| {
                    let old = old.get(&*file.path).copied();
                    match old {
                        Some(old) if Arc::ptr_eq(old, &file) => file,
                        Some(old) if **old == *file => old.clone(),
                        _ => file,
                    }
                });
                Diff::Files {
                    files: ordered(files.collect()),
                    is_too_large,
                }
            }
            Told::Failed(problem) => Diff::Failed(problem),
        };
        if old != Some(&diff) {
            self.known.insert(compared.clone(), diff);
            self.changed = true;
        }
    }

    /// Asks for what somebody wants to see, and for nothing else.
    fn reconcile(&mut self, now: Moment, connection: &mut Connection) {
        let is_connected = connection.state() == &State::Connected;
        let mut wanted = HashSet::new();
        for wish in self.watches.values() {
            if wish.is_active && self.is_in_git(wish) {
                let compared = self.compared(wish);
                if compared.problem(self.can.compare_all).is_none() {
                    wanted.insert(compared);
                }
            }
        }
        if !is_connected {
            // Nobody can say what a daemon can do before it is back.
            wanted.extend(self.asked.keys().cloned());
        }
        let way = self.can.way();
        self.asked.retain(|compared, asked| {
            let is_same = !is_connected || asked.way == way;
            let stays = is_same && wanted.contains(compared);
            if !stays && let Some(id) = asked.subscription {
                connection.unsubscribe(now, id);
            }
            stays
        });
        if !is_connected {
            return;
        }
        for compared in wanted {
            self.asked.entry(compared).or_insert_with_key(|compared| {
                let question = compared.question(way);
                Asked {
                    subscription: Some(connection.subscribe(now, question)),
                    way,
                    slot: None,
                    revisions: Revisions::default(),
                }
            });
        }
    }

    fn git(&self, wish: &Wish) -> Option<&Git> {
        let checkout = self.checkouts.get(checkout::normal(&wish.folder))?;
        checkout.git.as_ref()
    }

    fn is_in_git(&self, wish: &Wish) -> bool {
        self.git(wish).is_some()
    }

    fn compared(&self, wish: &Wish) -> Compared {
        let base = self.git(wish).and_then(|git| {
            if self.can.frames {
                git.comparison_base.as_deref()
            } else {
                git.base.as_deref()
            }
        });
        Compared::new(&wish.folder, wish.comparison, base, wish.ignores_spaces)
    }
}

fn ordered(files: Vec<Arc<File>>) -> Vec<Arc<File>> {
    let order = Tree::new(files.iter().map(|file| &**file)).order();
    order.into_iter().map(|at| files[at].clone()).collect()
}
