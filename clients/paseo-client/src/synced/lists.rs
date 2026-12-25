//! All lists of one connection.

use std::any::{Any, TypeId};
use std::collections::{HashMap, VecDeque};
use std::sync::Arc;
use std::time::Duration;

use paseo_protocol::SessionOutboundMessage;

use super::partition::{self, Partition, ReadId, Reads, Shown, View, fold, read};
use super::{Collection, Overlay, OverlayId, Resource};
use crate::connection::{Connection, Effect, QuestionId, State, SubscriptionId};
use crate::questions::Failure;
use crate::time::{Moment, Timers};

/// How many lists to keep after nobody watches them.
const KEPT: usize = 64;

type Watcher<R> = Box<dyn FnMut(&Shown<R>) + Send>;
type Reader<R> = Box<dyn FnOnce(Result<Arc<Collection<R>>, Failure>) + Send>;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct WatchId(u64);

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
struct Key(TypeId, Arc<str>);

impl Key {
    fn of<R: Resource>(list: &R) -> Self {
        Self(TypeId::of::<R>(), list.key().into())
    }
}

/// Keeps lists up to date over one connection. Everybody who watches the same list shares one
/// subscription.
///
/// Hand every effect of the connection to [`Lists::hear`] first, and call [`Lists::tick`] when
/// [`Lists::wake_at`] says so.
#[derive(Default)]
pub struct Lists {
    slots: HashMap<Key, Box<dyn AnySlot>>,
    subscriptions: HashMap<SubscriptionId, Key>,
    questions: HashMap<QuestionId, (Key, Asked)>,
    watches: HashMap<WatchId, Key>,
    /// The lists with a kept view, the last saved one at the end.
    kept: VecDeque<Key>,
    retries: Timers<Key>,
    next: u64,
}

#[derive(Debug, Clone, Copy)]
enum Asked {
    CatchUp(ReadId),
    /// Somebody wants the list once.
    Once(u64),
}

struct Slot<R: Resource> {
    list: R,
    partition: Partition<R>,
    kept: Option<View<R>>,
    /// Lists hear of the connection in the order in which somebody first watched them.
    opened: u64,
    subscription: Option<SubscriptionId>,
    watchers: Vec<(WatchId, Watcher<R>)>,
    readers: HashMap<u64, (Option<View<R>>, Reader<R>)>,
}

/// What came for a list.
enum Heard<'a> {
    Interrupted,
    Connected,
    Granted(&'a SessionOutboundMessage),
    Refused(Failure),
    Updated(&'a SessionOutboundMessage),
    Answered(Asked, Result<Arc<SessionOutboundMessage>, Failure>),
    Tick,
}

/// What a list wants from all the others.
#[derive(Default)]
struct Wants {
    subscribed: Option<SubscriptionId>,
    unsubscribed: Option<SubscriptionId>,
    asked: Vec<(QuestionId, Asked)>,
    retry_after: Option<Option<Duration>>,
    saved: bool,
    forgotten: bool,
}

trait AnySlot: Send {
    fn as_any(&mut self) -> &mut dyn Any;
    fn hear(&mut self, now: Moment, connection: &mut Connection, heard: Heard) -> Wants;
    fn unwatch(&mut self, now: Moment, connection: &mut Connection, id: WatchId) -> Wants;
    fn opened(&self) -> u64;
    fn drop_kept(&mut self);
    fn is_idle(&self) -> bool;
}

impl Lists {
    /// Watches a list. The watcher hears at once what there is, and then of every change.
    pub fn watch<R: Resource>(
        &mut self,
        now: Moment,
        connection: &mut Connection,
        list: R,
        mut watcher: impl FnMut(&Shown<R>) + Send + 'static,
    ) -> WatchId {
        let id = WatchId(self.next());
        let key = Key::of(&list);
        self.watches.insert(id, key);
        self.with(now, connection, list, |slot| {
            watcher(slot.partition.shown());
            let is_first = slot.watchers.is_empty();
            slot.watchers.push((id, Box::new(watcher)));
            if is_first {
                slot.opened = id.0;
                slot.partition.open(slot.kept.clone());
            }
        });
        id
    }

    pub fn unwatch(&mut self, now: Moment, connection: &mut Connection, id: WatchId) {
        if let Some(key) = self.watches.remove(&id)
            && let Some(slot) = self.slots.get_mut(&key)
        {
            let wants = slot.unwatch(now, connection, id);
            self.settle(now, key, wants);
        }
    }

    /// Tries again now, if the last attempt failed.
    pub fn retry<R: Resource>(&mut self, now: Moment, connection: &mut Connection, list: R) {
        self.with(now, connection, list, |slot| slot.partition.retry());
    }

    /// Shows something before the daemon agrees to it.
    pub fn overlay<R: Resource>(
        &mut self,
        now: Moment,
        connection: &mut Connection,
        list: R,
        overlay: Overlay<R>,
    ) -> OverlayId {
        let id = OverlayId(self.next());
        self.with(now, connection, list, |slot| {
            slot.partition.add(id, overlay)
        });
        id
    }

    /// The daemon agreed. The overlay goes as soon as the list shows it.
    pub fn agreed<R: Resource>(
        &mut self,
        now: Moment,
        connection: &mut Connection,
        list: R,
        id: OverlayId,
    ) {
        self.with(now, connection, list, |slot| slot.partition.agreed(id));
    }

    /// The daemon did not agree.
    pub fn undo<R: Resource>(
        &mut self,
        now: Moment,
        connection: &mut Connection,
        list: R,
        id: OverlayId,
    ) {
        self.with(now, connection, list, |slot| slot.partition.remove(id));
    }

    /// Reads a list once. It asks nobody if somebody watches the list and it is up to date.
    pub fn read<R: Resource>(
        &mut self,
        now: Moment,
        connection: &mut Connection,
        list: R,
        reader: impl FnOnce(Result<Arc<Collection<R>>, Failure>) + Send + 'static,
    ) {
        let id = self.next();
        let key = Key::of(&list);
        let asked = self.with(now, connection, list, |slot| {
            if slot.partition.shown().status == partition::Status::Ready
                && let Some(view) = slot.partition.view()
            {
                reader(Ok(view.list.clone()));
                return false;
            }
            slot.readers
                .insert(id, (slot.kept.clone(), Box::new(reader)));
            true
        });
        if asked && let Some(slot) = self.slots.get_mut(&key) {
            let slot = slot.as_any().downcast_mut::<Slot<R>>();
            let slot = slot.expect("the key names the type");
            let mut wants = Wants::default();
            slot.ask_once(now, connection, id, &mut wants);
            self.settle(now, key, wants);
        }
    }

    /// Takes what is for a list, and gives back everything else.
    pub fn hear(
        &mut self,
        now: Moment,
        connection: &mut Connection,
        effect: Effect,
    ) -> Option<Effect> {
        match effect {
            Effect::Interrupted => {
                self.tell_all(now, connection, || Heard::Interrupted);
                return Some(effect);
            }
            Effect::State(State::Connected) => {
                self.tell_all(now, connection, || Heard::Connected);
                return Some(effect);
            }
            Effect::State(State::Closed) => {
                self.slots.clear();
                self.watches.clear();
                return Some(effect);
            }
            Effect::Snapshot(id, message) => {
                let Some(key) = self.subscriptions.get(&id).cloned() else {
                    return Some(Effect::Snapshot(id, message));
                };
                self.tell(now, connection, key, Heard::Granted(&message));
            }
            Effect::Update(id, message) => {
                let Some(key) = self.subscriptions.get(&id).cloned() else {
                    return Some(Effect::Update(id, message));
                };
                self.tell(now, connection, key, Heard::Updated(&message));
            }
            Effect::Refused(id, failure) => {
                let Some(key) = self.subscriptions.get(&id).cloned() else {
                    return Some(Effect::Refused(id, failure));
                };
                self.tell(now, connection, key, Heard::Refused(failure));
            }
            Effect::Answer(id, answer) => {
                let Some((key, asked)) = self.questions.remove(&id) else {
                    return Some(Effect::Answer(id, answer));
                };
                self.tell(now, connection, key, Heard::Answered(asked, answer));
            }
            other => return Some(other),
        }
        None
    }

    /// When to call [`Lists::tick`], on the steady clock.
    pub fn wake_at(&self) -> Option<Duration> {
        self.retries.next()
    }

    /// Does the first thing that is due.
    pub fn tick(&mut self, now: Moment, connection: &mut Connection) {
        if let Some(key) = self.retries.take_due(now) {
            self.tell(now, connection, key, Heard::Tick);
        }
    }

    fn next(&mut self) -> u64 {
        self.next += 1;
        self.next
    }

    fn with<R: Resource, T>(
        &mut self,
        now: Moment,
        connection: &mut Connection,
        list: R,
        act: impl FnOnce(&mut Slot<R>) -> T,
    ) -> T {
        let key = Key::of(&list);
        let slot = self.slots.entry(key.clone());
        let slot = slot.or_insert_with(|| Box::new(Slot::new(list)));
        let slot = slot.as_any().downcast_mut::<Slot<R>>();
        let slot = slot.expect("the key names the type");
        let result = act(slot);
        let mut wants = Wants::default();
        slot.carry_out(now, connection, &mut wants);
        self.settle(now, key, wants);
        result
    }

    fn tell_all<'a>(
        &mut self,
        now: Moment,
        connection: &mut Connection,
        heard: impl Fn() -> Heard<'a>,
    ) {
        let mut keys: Vec<_> = self
            .slots
            .iter()
            .map(|(key, slot)| (slot.opened(), key.clone()))
            .collect();
        keys.sort_by_key(|(opened, _)| *opened);
        for (_, key) in keys {
            self.tell(now, connection, key, heard());
        }
    }

    fn tell(&mut self, now: Moment, connection: &mut Connection, key: Key, heard: Heard) {
        if let Some(slot) = self.slots.get_mut(&key) {
            let wants = slot.hear(now, connection, heard);
            self.settle(now, key, wants);
        }
    }

    fn settle(&mut self, now: Moment, key: Key, wants: Wants) {
        if let Some(id) = wants.unsubscribed {
            self.subscriptions.remove(&id);
        }
        if let Some(id) = wants.subscribed {
            self.subscriptions.insert(id, key.clone());
        }
        for (id, asked) in wants.asked {
            self.questions.insert(id, (key.clone(), asked));
        }
        match wants.retry_after {
            Some(Some(time)) => self.retries.set(now, time, key.clone()),
            Some(None) => self.retries.cancel(&key),
            None => {}
        }
        if wants.saved || wants.forgotten {
            self.kept.retain(|other| other != &key);
        }
        if wants.saved {
            self.kept.push_back(key.clone());
        }
        if self.kept.len() > KEPT
            && let Some(oldest) = self.kept.pop_front()
        {
            if let Some(slot) = self.slots.get_mut(&oldest) {
                slot.drop_kept();
            }
            self.tidy(&oldest);
        }
        self.tidy(&key);
    }

    fn tidy(&mut self, key: &Key) {
        if self.slots.get(key).is_some_and(|slot| slot.is_idle()) {
            self.slots.remove(key);
        }
    }
}

impl<R: Resource> Slot<R> {
    fn new(list: R) -> Self {
        Self {
            partition: Partition::new(list.clone()),
            list,
            kept: None,
            opened: 0,
            subscription: None,
            watchers: vec![],
            readers: HashMap::new(),
        }
    }

    fn ask_once(&self, now: Moment, connection: &mut Connection, id: u64, wants: &mut Wants) {
        if let Some((view, _)) = self.readers.get(&id) {
            let reads = Reads {
                list: self.list.clone(),
                after: view.as_ref().map(|view| view.cursor.clone()),
            };
            let question = connection.ask(now, reads);
            wants.asked.push((question, Asked::Once(id)));
        }
    }

    fn answered_once(
        &mut self,
        now: Moment,
        connection: &mut Connection,
        id: u64,
        answer: Result<Arc<SessionOutboundMessage>, Failure>,
        wants: &mut Wants,
    ) {
        let Some((view, reader)) = self.readers.remove(&id) else {
            return;
        };
        let folded = answer.and_then(|message| {
            let answer = read::<R>(&message)?;
            let has_newer = answer.has_newer;
            Ok((fold(view.as_ref(), answer)?, has_newer))
        });
        match folded {
            Err(failure) => reader(Err(failure)),
            Ok((view, true)) => {
                self.readers.insert(id, (Some(view), reader));
                self.ask_once(now, connection, id, wants);
            }
            Ok((view, false)) => {
                reader(Ok(view.list.clone()));
                self.kept = Some(view);
                wants.saved = true;
                wants.forgotten = false;
            }
        }
    }

    fn carry_out(&mut self, now: Moment, connection: &mut Connection, wants: &mut Wants) {
        while let Some(effect) = self.partition.next_effect() {
            match effect {
                partition::Effect::Subscribe(question) => {
                    let id = connection.subscribe(now, question);
                    self.subscription = Some(id);
                    wants.subscribed = Some(id);
                }
                partition::Effect::Unsubscribe => {
                    if let Some(id) = self.subscription.take() {
                        connection.unsubscribe(now, id);
                        wants.unsubscribed = Some(id);
                    }
                }
                partition::Effect::Read(id, question) => {
                    let question = connection.ask(now, question);
                    wants.asked.push((question, Asked::CatchUp(id)));
                }
                partition::Effect::Changed(shown) => {
                    for (_, watcher) in &mut self.watchers {
                        watcher(&shown);
                    }
                }
                partition::Effect::RetryAfter(time) => wants.retry_after = Some(time),
                partition::Effect::Saved => {
                    self.kept = self.partition.view().cloned();
                    wants.saved = true;
                    wants.forgotten = false;
                }
                partition::Effect::Forgotten => {
                    self.kept = None;
                    wants.saved = false;
                    wants.forgotten = true;
                }
            }
        }
    }
}

impl<R: Resource> AnySlot for Slot<R> {
    fn as_any(&mut self) -> &mut dyn Any {
        self
    }

    fn hear(&mut self, now: Moment, connection: &mut Connection, heard: Heard) -> Wants {
        let mut wants = Wants::default();
        let partition = &mut self.partition;
        match heard {
            Heard::Interrupted => partition.interrupted(),
            Heard::Connected => partition.connected(),
            Heard::Granted(message) => partition.granted(read(message)),
            Heard::Refused(failure) => partition.refused(failure),
            Heard::Updated(message) => {
                if let Some(update) = R::update(message) {
                    partition.update(update);
                }
            }
            Heard::Answered(Asked::CatchUp(id), answer) => {
                partition.answered(id, answer.and_then(|message| read(&message)));
            }
            Heard::Answered(Asked::Once(id), answer) => {
                self.answered_once(now, connection, id, answer, &mut wants);
            }
            Heard::Tick => partition.retry(),
        }
        self.carry_out(now, connection, &mut wants);
        wants
    }

    fn unwatch(&mut self, now: Moment, connection: &mut Connection, id: WatchId) -> Wants {
        let mut wants = Wants::default();
        self.watchers.retain(|(other, _)| *other != id);
        if self.watchers.is_empty() {
            self.partition.close();
        }
        self.carry_out(now, connection, &mut wants);
        wants
    }

    fn opened(&self) -> u64 {
        self.opened
    }

    fn drop_kept(&mut self) {
        self.kept = None;
    }

    fn is_idle(&self) -> bool {
        self.partition.is_idle()
            && self.kept.is_none()
            && self.watchers.is_empty()
            && self.readers.is_empty()
    }
}
