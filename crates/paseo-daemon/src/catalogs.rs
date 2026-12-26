//! Keeps what the providers offer, so that they are only asked again when it can have changed.

use std::collections::{HashMap, HashSet};
use std::io::ErrorKind;
use std::path::Path;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use futures_util::future::join_all;
use indexmap::{IndexMap, IndexSet};
use paseo_core::agents::{About, Catalog};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use tokio::sync::{Notify, Semaphore, watch};
use tokio::time::Instant;

use crate::adapters::catalog_file::{CatalogFile, Saved};
use crate::adapters::program::environment;
use crate::providers::Provider;
use crate::updates::{Update, Updates};

/// How long a provider may take to say what it offers, if the user chose nothing else.
pub const LIMIT: Duration = Duration::from_secs(120);
/// After this time a provider is asked again.
const FRESH: Duration = Duration::from_secs(30 * 60);
/// A provider that was asked in a round is due in the same round of the next time.
const SLACK: Duration = Duration::from_secs(1);
/// How often one provider is asked at once, for different folders.
const AT_ONCE: usize = 4;
/// A folder on a drive that does not answer counts as present.
const LOOK: Duration = Duration::from_secs(1);

/// Every provider with its id. The user's own come last.
pub type Providers = IndexMap<String, Arc<dyn Provider>>;

/// `None` stands for what belongs to no folder.
type Folder = Option<String>;

/// The providers as the settings make them.
pub struct Known {
    pub providers: Arc<Providers>,
    /// What the user chose for each of them.
    pub settings: Value,
    pub limit: Duration,
}

impl Known {
    pub fn new(providers: Providers) -> Self {
        Self {
            providers: Arc::new(providers),
            settings: Value::Null,
            limit: LIMIT,
        }
    }

    /// Whether `other` has the same provider, so that it offers the same.
    fn has_same(&self, other: &Self, id: &str) -> bool {
        let both = self.providers.contains_key(id) && other.providers.contains_key(id);
        both && self.asked_with(id) == other.asked_with(id)
    }

    /// The settings that can change what the provider offers, with those of the one it extends.
    fn asked_with(&self, id: &str) -> [Option<Value>; 2] {
        let asked = |id: &str| {
            let mut settings = self.settings[id].as_object()?.clone();
            // This only chooses among what a provider offers.
            settings.remove("shownModels");
            settings.retain(|_, value| !value.is_null());
            Some(Value::from(settings)).filter(|settings| *settings != json!({}))
        };
        let base = self.settings[id]["extends"].as_str();
        [asked(id), base.and_then(asked)]
    }

    /// The same with the daemon's environment. A hash, because both can have keys in them.
    fn hash(&self, id: &str) -> String {
        let mut hash = Sha256::new();
        hash.update(json!(self.asked_with(id)).to_string());
        for (name, value) in environment() {
            for part in [name, value] {
                hash.update(part.as_encoded_bytes());
                hash.update([0]);
            }
        }
        let hash = hash.finalize();
        hash.iter().map(|byte| format!("{byte:02x}")).collect()
    }
}

/// What is known of a provider's offer.
#[derive(Debug, Clone, PartialEq)]
pub enum Offered {
    /// It was not asked yet, or has not answered.
    Loading,
    /// It is not installed, or switched off.
    Missing,
    Broken(String),
    Ready {
        catalog: Arc<Catalog>,
        at: String,
    },
}

impl Offered {
    fn is_like(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Ready { catalog, .. }, Self::Ready { catalog: other, .. }) => catalog == other,
            _ => self == other,
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Entry {
    pub provider: String,
    pub about: About,
    pub offered: Offered,
}

/// The offers of all providers in a folder.
#[derive(Debug, Clone, PartialEq)]
pub struct Offer {
    pub cwd: Folder,
    pub entries: Vec<Entry>,
}

/// Why a provider is asked although it may have answered before. The second reason is the
/// stronger one.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Again {
    /// Time went by. Nobody hears of it unless the offer is another one.
    Time,
    /// The user wants to know.
    User,
}

/// A provider, and the folder that its offer is for.
type Key = (String, Folder);

#[derive(Default)]
struct Found {
    offered: Option<Offered>,
    /// To be asked again as soon as somebody wants to know.
    stale: Option<Again>,
    asking: Option<Asking>,
}

struct Asking {
    number: u64,
    /// Closed as soon as the answer is here.
    done: watch::Receiver<()>,
}

/// A folder that somebody asked for.
#[derive(Default)]
struct Place {
    /// The providers that were asked for this folder.
    asked: HashSet<String>,
    /// What clients know.
    told: Vec<Entry>,
    /// Held by everyone who waits for an answer.
    readers: Arc<()>,
}

struct State {
    known: Known,
    places: HashMap<Folder, Place>,
    found: HashMap<Key, Found>,
    /// Of the last question.
    number: u64,
    lanes: HashMap<String, Arc<Semaphore>>,
    /// When each provider that is asked from time to time was last asked everywhere.
    refreshed: IndexMap<String, Instant>,
    /// These are asked again because time went by.
    refreshing: HashSet<String>,
}

pub struct Catalogs {
    state: Mutex<State>,
    /// Where a provider is asked if there is no folder.
    home: String,
    updates: Arc<Updates>,
    /// The providers are not as before.
    replaced: Notify,
    /// For providers that are slow to ask.
    saved: Option<CatalogFile>,
}

impl Catalogs {
    pub fn new(known: Known, home: String, updates: Arc<Updates>) -> Self {
        let mut state = State {
            known,
            places: HashMap::new(),
            found: HashMap::new(),
            number: 0,
            lanes: HashMap::new(),
            refreshed: IndexMap::new(),
            refreshing: HashSet::new(),
        };
        state.keep_time();
        Self {
            state: Mutex::new(state),
            home,
            updates,
            replaced: Notify::new(),
            saved: None,
        }
    }

    /// Also keeps what slow providers offer while the daemon is off.
    pub fn keeping(self, file: CatalogFile) -> Self {
        Self {
            saved: Some(file),
            ..self
        }
    }

    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub fn providers(&self) -> Arc<Providers> {
        Arc::clone(&self.state().known.providers)
    }

    pub fn provider(&self, id: &str) -> Option<Arc<dyn Provider>> {
        self.state().known.providers.get(id).cloned()
    }

    /// Takes other providers. Only those with other settings are asked again.
    pub fn replace<E>(self: &Arc<Self>, make: impl FnOnce() -> Result<Known, E>) -> Result<(), E> {
        // Nothing comes between reading the settings and this, so the last change counts.
        let mut state = self.state();
        let next = make()?;
        let ids: IndexSet<_> = state
            .known
            .providers
            .keys()
            .chain(next.providers.keys())
            .collect();
        let changed = ids
            .into_iter()
            .filter(|id| !state.known.has_same(&next, id));
        let changed: Vec<_> = changed.cloned().collect();
        let gone = changed.iter().cloned();
        let gone = gone.filter(|id| !next.providers.contains_key(id));
        let gone: Vec<_> = gone.collect();
        if !gone.is_empty() && self.saved.is_some() {
            let this = Arc::clone(self);
            tokio::spawn(async move { this.forget(&gone).await });
        }
        state.found.retain(|(id, _), _| !changed.contains(id));
        for place in state.places.values_mut() {
            place.asked.retain(|id| !changed.contains(id));
        }
        state.known = next;
        state.refreshed.retain(|id, _| !changed.contains(id));
        state.keep_time();
        let folders: Vec<_> = state.places.keys().cloned().collect();
        self.tell(&mut state, &folders);
        for folder in &folders {
            self.ask(&mut state, folder, &changed, None, false);
        }
        self.replaced.notify_one();
        Ok(())
    }

    /// What is known at once. Providers that were not asked yet are asked now, and clients hear
    /// of their answers.
    pub fn now(self: &Arc<Self>, folder: &Folder) -> Vec<Entry> {
        let mut state = self.state();
        let all: Vec<_> = state.known.providers.keys().cloned().collect();
        self.ask(&mut state, folder, &all, None, false);
        state.place(folder).told.clone()
    }

    /// Waits for the answers of all providers.
    pub async fn all(self: &Arc<Self>, folder: &Folder) -> Vec<Entry> {
        let all: Vec<_> = self.providers().keys().cloned().collect();
        self.read(folder, &all, false).await
    }

    /// Waits for the answer of one provider, which is asked again if it failed in this folder the
    /// last time. `None` if there is no such provider.
    pub async fn one(self: &Arc<Self>, folder: &Folder, id: &str) -> Option<Entry> {
        let all = self.read(folder, &[id.to_owned()], true).await;
        all.into_iter().find(|entry| entry.provider == id)
    }

    /// The model for an agent that names none. The provider decides by itself if it cannot say.
    pub async fn default_model(self: &Arc<Self>, id: &str, cwd: &str) -> Option<String> {
        let folder = Some(cwd.to_owned());
        let entries = self.read(&folder, &[id.to_owned()], true).await;
        let entry = entries.into_iter().find(|entry| entry.provider == id)?;
        let Offered::Ready { catalog, .. } = entry.offered else {
            return None;
        };
        let models = || catalog.models.iter().filter(|model| !model.retired);
        let preferred = models().find(|model| model.is_default());
        let preferred = preferred.or_else(|| models().next());
        preferred.map(|model| model.id.clone())
    }

    /// `retry` also asks providers again that failed the last time.
    async fn read(self: &Arc<Self>, folder: &Folder, ids: &[String], retry: bool) -> Vec<Entry> {
        let (waits, _reader) = {
            let mut state = self.state();
            let reader = Arc::clone(&state.place(folder).readers);
            (self.ask(&mut state, folder, ids, None, retry), reader)
        };
        ended(waits).await;
        self.state().place(folder).told.clone()
    }

    /// Asks again because the user wants to know. Without ids, it asks all providers, and without
    /// a folder, for every folder.
    pub async fn refresh(self: &Arc<Self>, folder: &Folder, ids: Option<Vec<String>>) {
        let known = self.providers();
        let ids: Vec<_> = match ids.filter(|ids| !ids.is_empty()) {
            Some(ids) => {
                let ids: IndexSet<_> = ids.into_iter().collect();
                ids.into_iter()
                    .filter(|id| known.contains_key(id))
                    .collect()
            }
            None => known.keys().cloned().collect(),
        };
        if folder.is_none() {
            return self.refresh_everywhere(&ids, Again::User).await;
        }
        let waits = {
            let mut state = self.state();
            state.note_time(&ids);
            self.ask(&mut state, folder, &ids, Some(Again::User), false)
        };
        ended(waits).await;
    }

    /// Asks one provider again for what belongs to no folder.
    pub async fn ask_again(self: &Arc<Self>, id: &str) -> Option<Offered> {
        let ids = [id.to_owned()];
        let waits = {
            let mut state = self.state();
            state.note_time(&ids);
            self.ask(&mut state, &None, &ids, Some(Again::User), false)
        };
        ended(waits).await;
        let mut state = self.state();
        let mut told = state.place(&None).told.iter();
        told.find(|entry| entry.provider == id)
            .map(|entry| entry.offered.clone())
    }

    async fn refresh_everywhere(self: &Arc<Self>, ids: &[String], again: Again) {
        let waits = {
            let mut state = self.state();
            state.note_time(ids);
            // This comes first, so that providers with one offer for all folders are asked once.
            self.ask(&mut state, &None, ids, Some(again), false)
        };
        ended(waits).await;
        let folders: Vec<_> = {
            let mut state = self.state();
            for ((id, folder), found) in &mut state.found {
                let is_asked = again == Again::Time && found.asking.is_some();
                if folder.is_some() && ids.contains(id) && !is_asked {
                    found.asking = None;
                    found.stale = found.stale.max(Some(again));
                }
            }
            state.places.keys().flatten().cloned().collect()
        };
        let looks = folders.into_iter().map(async |folder| {
            let is_gone = is_gone(&folder).await;
            (Some(folder), is_gone)
        });
        let looks = join_all(looks).await;
        let waits: Vec<_> = {
            let mut state = self.state();
            let mut waits = vec![];
            for (folder, is_gone) in looks {
                let Some(place) = state.places.get(&folder) else {
                    continue;
                };
                if !is_gone {
                    waits.extend(self.ask(&mut state, &folder, ids, None, false));
                } else if Arc::strong_count(&place.readers) == 1 {
                    // Whoever asks for this folder again starts anew.
                    state.places.remove(&folder);
                    state.found.retain(|(_, of), _| *of != folder);
                }
            }
            waits
        };
        ended(waits).await;
    }

    /// Asks each provider again from time to time, one after another. Never ends.
    pub async fn keep_fresh(self: Arc<Self>) {
        loop {
            let count = self.state().refreshed.len();
            let round = async {
                match u32::try_from(count) {
                    Ok(count @ 1..) => tokio::time::sleep(FRESH / count).await,
                    _ => std::future::pending().await,
                }
            };
            tokio::select! {
                () = round => {}
                () = self.replaced.notified() => continue,
            }
            let due = self.state().take_due();
            if let Some(id) = due {
                let this = Arc::clone(&self);
                // A slow one does not hold up the others.
                tokio::spawn(async move {
                    let ids = [id];
                    this.refresh_everywhere(&ids, Again::Time).await;
                    this.state().refreshing.remove(&ids[0]);
                });
            }
        }
    }

    /// Asks the providers that have not answered yet, or all of them `again`. Gives something to
    /// wait for.
    fn ask(
        self: &Arc<Self>,
        state: &mut State,
        folder: &Folder,
        ids: &[String],
        again: Option<Again>,
        retry: bool,
    ) -> Vec<watch::Receiver<()>> {
        let mut waits = vec![];
        // Clients also hear of a new folder.
        state.place(folder);
        for id in ids {
            let Some(provider) = state.known.providers.get(id).cloned() else {
                continue;
            };
            let about = provider.about();
            if about.disabled {
                continue;
            }
            state.place(folder).asked.insert(id.clone());
            let key = key(id, &*provider, folder);
            let found = state.found.entry(key.clone()).or_default();
            if let Some(asking) = &found.asking
                && again != Some(Again::User)
            {
                waits.push(asking.done.clone());
                continue;
            }
            // What belongs to no folder waits for the user.
            let failed = matches!(found.offered, Some(Offered::Broken(_)));
            let retry = retry && failed && folder.is_some();
            if again.is_none() && found.offered.is_some() && found.stale.is_none() && !retry {
                continue;
            }
            let again = again.max(found.stale.take());
            state.number += 1;
            let number = state.number;
            let (sender, done) = watch::channel(());
            let asking = Asking {
                number,
                done: done.clone(),
            };
            found.asking = Some(asking);
            waits.push(done);
            let lane = state.lanes.entry(id.clone());
            let lane = lane.or_insert_with(|| Arc::new(Semaphore::new(AT_ONCE)));
            let (lane, limit) = (Arc::clone(lane), state.known.limit);
            let folder = folder.clone().unwrap_or_else(|| self.home.clone());
            let saves = key.1.is_none() && provider.is_slow_to_ask();
            let settings = saves.then(|| state.known.hash(id));
            let this = Arc::clone(self);
            tokio::spawn(async move {
                // Closed at the very end, also after a panic.
                let _done = sender;
                let _turn = lane.acquire_owned().await;
                if this.state().is_asked(&key, number) {
                    let known = match &settings {
                        Some(settings) if again != Some(Again::User) => {
                            this.saved(&key.0, settings, &*provider).await
                        }
                        _ => None,
                    };
                    let offered = match known {
                        Some(known) => known,
                        None => {
                            let offered = offered(&*provider, &folder, &about.label, limit).await;
                            if let Some(settings) = settings {
                                this.save(&key, number, settings, &*provider, &offered)
                                    .await;
                            }
                            offered
                        }
                    };
                    this.take(&key, number, again, offered);
                }
            });
        }
        self.tell(state, std::slice::from_ref(folder));
        waits
    }

    /// What a slow provider offered before the daemon started, if that still counts.
    async fn saved(&self, id: &str, settings: &str, provider: &dyn Provider) -> Option<Offered> {
        let saved = self.saved.as_ref()?.get(id).await?;
        let is_same = saved.settings == settings && Some(saved.program) == version(provider).await;
        is_same.then(|| Offered::Ready {
            catalog: Arc::new(saved.catalog),
            at: saved.at,
        })
    }

    async fn save(
        &self,
        key: &Key,
        number: u64,
        settings: String,
        provider: &dyn Provider,
        offered: &Offered,
    ) {
        if let (Some(file), Offered::Ready { catalog, at }) = (&self.saved, offered)
            && let Some(program) = version(provider).await
            && self.state().is_asked(key, number)
        {
            let saved = Saved {
                settings,
                program,
                at: at.clone(),
                catalog: Catalog::clone(catalog),
            };
            file.set(&key.0, Some(saved)).await;
        }
    }

    async fn forget(&self, ids: &[String]) {
        if let Some(file) = &self.saved {
            for id in ids {
                file.set(id, None).await;
            }
        }
    }

    /// Takes a provider's answer, unless it was asked again in the meantime.
    fn take(&self, key: &Key, number: u64, again: Option<Again>, offered: Offered) {
        let mut state = self.state();
        if !state.is_asked(key, number) {
            return;
        }
        let Some(found) = state.found.get_mut(key) else {
            return;
        };
        found.asking = None;
        if let Offered::Broken(error) = &offered {
            tracing::warn!(
                provider = key.0,
                error,
                "cannot tell what a provider offers"
            );
        }
        if let (Some(Again::Time), Some(before)) = (again, &found.offered) {
            let is_ready = |offered: &Offered| matches!(offered, Offered::Ready { .. });
            if is_ready(before) && !is_ready(&offered) || before.is_like(&offered) {
                return;
            }
        }
        found.offered = Some(offered);
        let folders: Vec<_> = match key.1 {
            Some(_) => vec![key.1.clone()],
            None => state.places.keys().cloned().collect(),
        };
        self.tell(&mut state, &folders);
    }

    /// Tells clients about the folders where the offers are not as before.
    fn tell(&self, state: &mut State, folders: &[Folder]) {
        for folder in folders {
            let entries = state.entries(folder);
            let Some(place) = state.places.get_mut(folder) else {
                continue;
            };
            if place.told != entries {
                place.told.clone_from(&entries);
                let cwd = folder.clone();
                let offer = Box::new(Offer { cwd, entries });
                self.updates.publish(Update::Providers(offer));
            }
        }
    }
}

impl State {
    fn is_asked(&self, key: &Key, number: u64) -> bool {
        let asking = self.found.get(key).and_then(|found| found.asking.as_ref());
        asking.is_some_and(|asking| asking.number == number)
    }

    fn place(&mut self, folder: &Folder) -> &mut Place {
        self.places.entry(folder.clone()).or_default()
    }

    fn entries(&self, folder: &Folder) -> Vec<Entry> {
        let asked = self.places.get(folder).map(|place| &place.asked);
        let entries = self.known.providers.iter().map(|(id, provider)| {
            let about = provider.about();
            let found = asked.filter(|asked| asked.contains(id));
            let found = found.and_then(|_| self.found.get(&key(id, &**provider, folder)));
            let offered = found.and_then(|found| found.offered.clone());
            Entry {
                provider: id.clone(),
                offered: match about.disabled {
                    true => Offered::Missing,
                    false => offered.unwrap_or(Offered::Loading),
                },
                about,
            }
        });
        entries.collect()
    }

    /// Providers that are new here count as asked now.
    fn keep_time(&mut self) {
        let now = Instant::now();
        for (id, provider) in self.known.providers.iter() {
            if !provider.about().disabled && !provider.is_slow_to_ask() {
                self.refreshed.entry(id.clone()).or_insert(now);
            }
        }
    }

    fn note_time(&mut self, ids: &[String]) {
        for id in ids {
            if let Some(at) = self.refreshed.get_mut(id) {
                *at = Instant::now();
            }
        }
    }

    /// The provider that has waited longest, if it is time to ask it again.
    fn take_due(&mut self) -> Option<String> {
        let is_due =
            |id: &str, at: &Instant| at.elapsed() + SLACK >= FRESH && !self.refreshing.contains(id);
        let due = self.refreshed.iter().filter(|(id, at)| is_due(id, at));
        let id = due.min_by_key(|(_, at)| **at)?.0.clone();
        self.refreshing.insert(id.clone());
        Some(id)
    }
}

fn key(id: &str, provider: &dyn Provider, folder: &Folder) -> Key {
    let folder = folder
        .clone()
        .filter(|_| !provider.offers_same_everywhere());
    (id.to_owned(), folder)
}

/// Changes when the provider's program is replaced. `None` if it is not installed.
async fn version(provider: &dyn Provider) -> Option<String> {
    let about = tokio::fs::metadata(provider.program()?).await.ok()?;
    let changed = about.modified().ok()?;
    let changed = changed.duration_since(std::time::UNIX_EPOCH).ok()?;
    Some(format!("{}:{}", changed.as_nanos(), about.len()))
}

async fn offered(provider: &dyn Provider, folder: &str, label: &str, limit: Duration) -> Offered {
    match tokio::time::timeout(limit, provider.catalog(folder)).await {
        Ok(Ok(Some(catalog))) => Offered::Ready {
            catalog: Arc::new(catalog),
            at: format!("{:.3}", jiff::Timestamp::now()),
        },
        Ok(Ok(None)) => Offered::Missing,
        Ok(Err(error)) => Offered::Broken(error.0),
        Err(_) => {
            let limit = limit.as_millis();
            Offered::Broken(format!("Timed out refreshing {label} after {limit}ms"))
        }
    }
}

async fn ended(waits: Vec<watch::Receiver<()>>) {
    join_all(waits.into_iter().map(async |mut wait| {
        // Nothing is ever sent, so this is the end.
        while wait.changed().await.is_ok() {}
    }))
    .await;
}

/// Asking a provider about a folder that is gone could take until the limit.
async fn is_gone(folder: &str) -> bool {
    let look = tokio::time::timeout(LOOK, tokio::fs::metadata(Path::new(folder))).await;
    let gone = [ErrorKind::NotFound, ErrorKind::NotADirectory];
    matches!(look, Ok(Err(error)) if gone.contains(&error.kind()))
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;
    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

    use futures_util::future::BoxFuture;
    use paseo_core::agents::Model;
    use serde_json::json;
    use tokio::sync::mpsc;

    use super::*;
    use crate::adapters::files::TestFolder;
    use crate::providers::{Opened, Opening, ProviderError};

    /// Offers a model with the number of the question.
    #[derive(Default)]
    struct Counting {
        asked: AtomicUsize,
        everywhere: bool,
        disabled: bool,
        slow: bool,
        /// Always offers the same.
        constant: bool,
        broken: AtomicBool,
        /// Never answers.
        deaf: bool,
        program: Option<PathBuf>,
    }

    impl Provider for Counting {
        fn about(&self) -> About {
            About {
                label: "Counting".into(),
                disabled: self.disabled,
                ..About::default()
            }
        }

        fn catalog<'a>(
            &'a self,
            _: &'a str,
        ) -> BoxFuture<'a, Result<Option<Catalog>, ProviderError>> {
            Box::pin(async {
                let number = self.asked.fetch_add(1, Ordering::SeqCst) + 1;
                if self.deaf {
                    std::future::pending::<()>().await;
                }
                if self.broken.load(Ordering::SeqCst) {
                    return Err(ProviderError("odd".into()));
                }
                let number = if self.constant { 0 } else { number };
                let model = |id: String, retired| Model {
                    id,
                    retired,
                    ..Model::default()
                };
                Ok(Some(Catalog {
                    models: vec![model("old".into(), true), model(number.to_string(), false)],
                    modes: vec![],
                }))
            })
        }

        fn offers_same_everywhere(&self) -> bool {
            self.everywhere
        }

        fn is_slow_to_ask(&self) -> bool {
            self.slow
        }

        fn program(&self) -> Option<PathBuf> {
            self.program.clone()
        }

        fn open(&self, _: Opening) -> BoxFuture<'_, Result<Opened, ProviderError>> {
            unreachable!()
        }
    }

    struct Test {
        catalogs: Arc<Catalogs>,
        counting: Arc<Counting>,
        news: mpsc::UnboundedReceiver<Folder>,
    }

    fn known(counting: &Arc<Counting>, settings: Value) -> Known {
        let provider: Arc<dyn Provider> = Arc::clone(counting) as _;
        Known {
            settings: json!({ "c": settings }),
            ..Known::new(IndexMap::from([("c".to_owned(), provider)]))
        }
    }

    impl Test {
        fn new(counting: Counting) -> Self {
            let (sender, news) = mpsc::unbounded_channel();
            let updates = Updates::default();
            updates.listen(move |update| {
                if let Update::Providers(offer) = &**update {
                    let _ = sender.send(offer.cwd.clone());
                }
                true
            });
            let counting = Arc::new(counting);
            let known = known(&counting, Value::Null);
            let catalogs = Catalogs::new(known, "/".into(), Arc::new(updates));
            Self {
                catalogs: Arc::new(catalogs),
                counting,
                news,
            }
        }

        fn asked(&self) -> usize {
            self.counting.asked.load(Ordering::SeqCst)
        }

        async fn model(&self, folder: &Folder) -> String {
            model(&self.catalogs.one(folder, "c").await.unwrap().offered)
        }

        fn news(&mut self) -> Vec<Folder> {
            let mut news: Vec<_> = std::iter::from_fn(|| self.news.try_recv().ok()).collect();
            news.sort();
            news
        }
    }

    fn model(offered: &Offered) -> String {
        match offered {
            Offered::Ready { catalog, .. } => catalog.models[1].id.clone(),
            other => format!("{other:?}"),
        }
    }

    #[tokio::test]
    async fn a_provider_is_asked_once_for_each_folder() {
        let mut test = Test::new(Counting::default());
        let (none, root) = (None, Some("/".to_owned()));
        let first = test.catalogs.now(&none);
        assert_eq!(first[0].offered, Offered::Loading);
        assert_eq!(test.news(), vec![None], "clients hear that it is asked");
        assert_eq!(test.news.recv().await, Some(None));
        assert_eq!(model(&test.catalogs.now(&none)[0].offered), "1");
        assert_eq!(test.model(&root).await, "2");
        assert_eq!(test.model(&root).await, "2");
        assert_eq!(test.asked(), 2);
        assert_eq!(test.catalogs.one(&none, "x").await, None);

        let everywhere = Test::new(Counting {
            everywhere: true,
            ..Counting::default()
        });
        let both = join_all([everywhere.model(&none), everywhere.model(&root)]);
        assert_eq!(both.await, ["1", "1"]);

        let off = Test::new(Counting {
            disabled: true,
            ..Counting::default()
        });
        assert_eq!(off.catalogs.now(&none)[0].offered, Offered::Missing);
        assert_eq!(off.asked(), 0);
    }

    #[tokio::test]
    async fn the_user_can_have_it_asked_again() {
        let folder = TestFolder::new();
        let mut test = Test::new(Counting::default());
        let (none, root) = (None, Some("/".to_owned()));
        let gone = Some(folder.0.join("gone").to_string_lossy().into_owned());
        for folder in [&none, &root, &gone] {
            test.model(folder).await;
        }
        test.news();
        test.catalogs.refresh(&root, None).await;
        assert_eq!((test.asked(), test.news()), (4, vec![root.clone()]));
        // The folder that is gone is forgotten.
        test.catalogs.refresh(&none, Some(vec!["c".into()])).await;
        assert_eq!((test.asked(), test.news()), (6, vec![none.clone(), root]));
        assert_eq!(test.model(&gone).await, "7");
        test.catalogs.refresh(&none, Some(vec!["x".into()])).await;
        assert_eq!(test.asked(), 7);
    }

    #[tokio::test]
    async fn a_failure_stays_until_an_agent_needs_a_model() {
        let test = Test::new(Counting::default());
        let root = Some("/".to_owned());
        let broken = |broken| test.counting.broken.store(broken, Ordering::SeqCst);
        broken(true);
        let error = Offered::Broken("odd".into());
        assert_eq!(test.catalogs.all(&root).await[0].offered, error);
        broken(false);
        assert_eq!(test.catalogs.all(&root).await[0].offered, error);
        let model = test.catalogs.default_model("c", "/").await;
        assert_eq!(model.as_deref(), Some("2"));
        assert_eq!(test.model(&root).await, "2");
    }

    #[tokio::test]
    async fn one_provider_that_failed_is_asked_again_in_a_folder() {
        let test = Test::new(Counting::default());
        let broken = |broken| test.counting.broken.store(broken, Ordering::SeqCst);
        for folder in [Some("/".to_owned()), None] {
            broken(true);
            let failed = test.catalogs.all(&folder).await.remove(0).offered;
            assert_eq!(failed, Offered::Broken("odd".into()));
            broken(false);
            let entry = test.catalogs.one(&folder, "c").await.unwrap();
            assert_eq!(entry.offered == failed, folder.is_none());
        }
    }

    #[tokio::test]
    async fn only_other_settings_ask_again() {
        let mut test = Test::new(Counting::default());
        let none = None;
        test.model(&none).await;
        test.news();
        let replace = |settings: Value| {
            let known = known(&test.counting, settings);
            test.catalogs.replace(|| Ok::<_, ()>(known)).unwrap();
        };
        replace(json!({ "shownModels": ["1"] }));
        assert_eq!(test.model(&none).await, "1");
        replace(json!({ "env": { "A": "1" } }));
        assert_eq!(test.catalogs.now(&none)[0].offered, Offered::Loading);
        assert_eq!(test.model(&none).await, "2");
        let empty = Known::new(Providers::new());
        test.catalogs.replace(|| Ok::<_, ()>(empty)).unwrap();
        assert_eq!(test.catalogs.now(&none), []);
        assert_eq!(test.news(), [None, None, None]);
    }

    #[tokio::test(start_paused = true)]
    async fn time_asks_again_but_never_makes_it_worse() {
        let mut test = Test::new(Counting {
            constant: true,
            ..Counting::default()
        });
        let none = None;
        test.model(&none).await;
        test.news();
        tokio::spawn(Arc::clone(&test.catalogs).keep_fresh());
        tokio::time::sleep(FRESH + SLACK).await;
        assert_eq!((test.asked(), test.news()), (2, vec![]));
        test.counting.broken.store(true, Ordering::SeqCst);
        tokio::time::sleep(FRESH).await;
        assert_eq!((test.asked(), test.news()), (3, vec![]));
        assert_eq!(test.model(&none).await, "0");
        // The user hears of the failure.
        test.catalogs.refresh(&none, None).await;
        assert_eq!(test.news(), [None]);
    }

    #[tokio::test(start_paused = true)]
    async fn a_slow_provider_waits_for_the_user() {
        let test = Test::new(Counting {
            slow: true,
            ..Counting::default()
        });
        test.model(&None).await;
        tokio::spawn(Arc::clone(&test.catalogs).keep_fresh());
        tokio::time::sleep(FRESH * 2).await;
        assert_eq!(test.asked(), 1);
        test.catalogs.refresh(&None, None).await;
        assert_eq!(test.asked(), 2);
    }

    #[tokio::test]
    async fn what_a_slow_provider_offers_outlives_the_daemon() {
        let folder = TestFolder::new();
        let program = folder.0.join("program");
        std::fs::write(&program, "1").unwrap();
        let counting = Arc::new(Counting {
            slow: true,
            everywhere: true,
            program: Some(program.clone()),
            ..Counting::default()
        });
        let start = |settings: Value| {
            let known = known(&counting, settings);
            let catalogs = Catalogs::new(known, "/".into(), Arc::default());
            Arc::new(catalogs.keeping(CatalogFile::new(folder.0.join("saved"))))
        };
        let work = Some("/".to_owned());
        let offered = async |settings: Value| {
            let catalogs = start(settings);
            catalogs.one(&work, "c").await.unwrap().offered
        };
        let first = offered(json!({ "shownModels": ["a"] })).await;
        assert_eq!(offered(Value::Null).await, first);
        assert_eq!(counting.asked.load(Ordering::SeqCst), 1);
        // Another program, other settings, or the user's wish.
        std::fs::write(&program, "22").unwrap();
        assert_ne!(offered(Value::Null).await, first);
        assert_eq!(counting.asked.load(Ordering::SeqCst), 2);
        offered(json!({ "env": { "A": "secret" } })).await;
        assert_eq!(counting.asked.load(Ordering::SeqCst), 3);
        let saved = std::fs::read_to_string(folder.0.join("saved")).unwrap();
        assert!(!saved.contains("secret"));
        start(json!({ "env": { "A": "secret" } }))
            .refresh(&None, None)
            .await;
        assert_eq!(counting.asked.load(Ordering::SeqCst), 4);
    }

    #[tokio::test(start_paused = true)]
    async fn a_provider_that_never_answers_is_given_up() {
        let test = Test::new(Counting {
            deaf: true,
            ..Counting::default()
        });
        let entry = test.catalogs.one(&None, "c").await.unwrap();
        let error = "Timed out refreshing Counting after 120000ms";
        assert_eq!(entry.offered, Offered::Broken(error.into()));
    }
}
