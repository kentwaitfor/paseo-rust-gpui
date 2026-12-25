//! Looks at the pull requests that agents watch, and brings them the news.
//!
//! Every change is saved before it counts. The letters go through the queues of the agents, which are saved as well, so an
//! agent gets each piece of news once, also if the daemon ends in between.

use std::collections::{BTreeSet, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use futures_util::future::BoxFuture;
use indexmap::IndexMap;
use jiff::Timestamp;
use paseo_core::agents::letters::{Letter, Sender};
use paseo_core::agents::{Going, Watch};
use paseo_core::remotes::HostKind;
use paseo_core::watches::{self, Saved, Snapshot, State, Status, Watched, Watcher};
use serde::Serialize;
use tokio::sync::{Mutex, Notify, oneshot};
use tokio::time::{Instant, sleep_until};
use uuid::Uuid;

use crate::adapters::files::{read_optional, write_private};
use crate::agents::now;
use crate::code_hosts::{AskedRequest, Failure, Pace, Pause};

/// The first look waits a moment, so that one question can be about several pull requests.
const FIRST: Duration = Duration::from_millis(25);
const BETWEEN: Duration = Duration::from_secs(15);
/// Looks fall on multiples of this, for the same reason.
const STEP: Duration = Duration::from_secs(5);
/// The same for pull requests that are looked at one by one. It counts from the end of the last look.
const BETWEEN_APART: Duration = Duration::from_secs(20);
/// It doubles with each failure, but not beyond this.
const LONGEST: Duration = Duration::from_secs(300);
/// Far away, but not so far that it does not fit into a time.
const LATER: Duration = Duration::from_secs(24 * 60 * 60);

const OVER: &str = "Background work is no longer available to stop";

/// Where a pull request is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Found {
    /// Paseo's name for the kind of code host.
    pub forge: String,
    /// The one way in which its address is written.
    pub url: String,
}

/// The code hosts.
pub trait Sources: Send + Sync + 'static {
    /// Finds out where the pull request at an address is. This can ask the host.
    fn find<'a>(&'a self, address: &'a str) -> BoxFuture<'a, Result<Found, String>>;

    /// Whether pull requests can be watched on hosts of this kind.
    fn can_watch(&self, forge: &str) -> bool;

    /// The address as hosts of this kind write it. `None` if it is no pull request of theirs.
    fn url(&self, forge: &str, address: &str) -> Option<String>;

    fn describe(&self, forge: &str, url: &str) -> String;

    /// The host that is asked about a pull request.
    fn host(&self, forge: &str, url: &str) -> String;

    fn pace(&self, forge: &str, host: &str) -> Pace;

    /// Whether the host should not be asked for a while.
    fn pause(&self, forge: &str, host: &str) -> Option<Pause>;

    /// What these are like now, in the same order. All are on one host.
    fn look<'a>(
        &'a self,
        forge: &'a str,
        host: &'a str,
        asked: &'a [AskedRequest],
    ) -> BoxFuture<'a, Vec<Result<Snapshot, Failure>>>;
}

/// The agents of the daemon.
pub trait Audience: Send + Sync + 'static {
    /// Whether the agent is there and not archived.
    fn is_active(&self, agent: String) -> BoxFuture<'static, bool>;

    /// Ends when the letter is in the agent's queue, and saved there. A letter with the id of an earlier one is that one.
    fn send(&self, to: String, letter: Letter) -> BoxFuture<'static, Result<(), String>>;

    /// Takes letters about these pull requests out of the agent's queue. Returns the address of the first one.
    fn take_back(&self, agent: String, urls: HashSet<String>)
    -> BoxFuture<'static, Option<String>>;

    /// This is all that the agent watches now.
    fn show(&self, agent: String, all: Vec<Going>) -> BoxFuture<'static, ()>;
}

/// What an agent hears when it begins to watch a pull request.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Begun {
    pub url: String,
    #[serde(flatten)]
    pub status: Status,
    /// Not if the pull request is closed.
    pub subscribed: bool,
    /// The last look failed, or there was none yet.
    pub stale: bool,
}

/// The regular looks at one pull request.
struct Looks {
    /// An answer to an earlier series of looks does not count.
    series: Uuid,
    forge: String,
    /// `None` while somebody looks.
    due: Option<Duration>,
    is_stale: bool,
    /// How often in a row it failed.
    failures: u32,
    /// Ends a look that nobody needs any more. Only for those that are not shared.
    stop: Option<oneshot::Sender<()>>,
    /// Those who wait for the first answer, because nobody watched it before.
    waiting: Vec<(String, oneshot::Sender<Result<Begun, String>>)>,
}

struct Desk {
    watches: watches::Watches,
    /// Whoever comes first is first if a host has too many of them.
    looks: IndexMap<String, Looks>,
    /// How many looks go on now, by the kinds and names of their hosts.
    asked: HashMap<(String, String), usize>,
    /// Whether the file has everything that is in `watches`.
    is_saved: bool,
    /// The file could not be read. Nobody can watch anything then, so that it stays as it is.
    is_broken: bool,
    is_closed: bool,
}

pub struct Watches {
    desk: Mutex<Desk>,
    sources: Arc<dyn Sources>,
    agents: Arc<dyn Audience>,
    file: PathBuf,
    start: Instant,
    wake: Notify,
}

impl Watches {
    /// Goes on with what an earlier daemon left. The queues of the agents have to be there already.
    pub async fn start(
        home: &Path,
        sources: Arc<dyn Sources>,
        agents: Arc<dyn Audience>,
    ) -> Arc<Self> {
        let this = Arc::new(Self {
            desk: Mutex::new(Desk {
                watches: watches::Watches::default(),
                looks: IndexMap::new(),
                asked: HashMap::new(),
                is_saved: true,
                is_broken: false,
                is_closed: false,
            }),
            sources,
            agents,
            file: home.join("change-request-watches.json"),
            start: Instant::now(),
            wake: Notify::new(),
        });
        this.restore(&mut *this.desk.lock().await).await;
        tokio::spawn(Arc::clone(&this).work());
        this
    }

    /// The agent watches a pull request from now on.
    pub async fn watch(&self, agent: &str, address: &str) -> Result<Begun, String> {
        {
            let mut desk = self.desk.lock().await;
            if desk.is_closed {
                return Err("Change request watches are closed".into());
            }
            if desk.is_broken {
                return Err("Change request watches could not recover.".into());
            }
            if let Some(known) = self.known(&desk, address) {
                return self.begin(&mut desk, agent, &known, None).await;
            }
        }
        let found = self.sources.find(address).await?;
        let answer = {
            let mut desk = self.desk.lock().await;
            if desk.watches.get(&found.url).is_some() {
                return self.begin(&mut desk, agent, &found, None).await;
            }
            if desk.is_closed {
                return Err("Agent is no longer active".into());
            }
            let (answer, answered) = oneshot::channel();
            let is_new = !desk.looks.contains_key(&found.url);
            let pause = self
                .sources
                .pause(&found.forge, &self.sources.host(&found.forge, &found.url));
            if let Some(pause) = pause.filter(|_| is_new) {
                return Err(pause.why);
            }
            let looks = self.looks_at(&mut desk, &found.forge, &found.url);
            looks.waiting.push((agent.to_owned(), answer));
            answered
        };
        self.wake.notify_one();
        let ended = |_| Err("Change request observation ended".into());
        answer.await.unwrap_or_else(ended)
    }

    /// The agent gets no more news about a pull request, and none that it did not see yet. Returns the address, and whether
    /// there was anything to end.
    pub async fn unwatch(&self, agent: &str, address: &str) -> Result<(String, bool), String> {
        {
            let mut desk = self.desk.lock().await;
            if let Some(Found { url, .. }) = self.known(&desk, address) {
                let left = self.leave(&mut desk, agent, HashSet::from([url.clone()]));
                return Ok((url, left.await?.is_some()));
            }
            // Nobody watches it, but there may be news that did not arrive yet.
            let address = address.trim();
            let kinds = HostKind::ALL.iter();
            let urls = kinds.filter_map(|kind| self.sources.url(kind.id(), address));
            let urls = urls.chain([address.to_owned()]).collect();
            if let Some(url) = self.leave(&mut desk, agent, urls).await? {
                return Ok((url, true));
            }
        }
        let Found { url, .. } = self.sources.find(address).await?;
        let mut desk = self.desk.lock().await;
        let left = self.leave(&mut desk, agent, HashSet::from([url.clone()]));
        let left = left.await?;
        Ok((url, left.is_some()))
    }

    /// The user ends a watch of an agent. `token` is from the agent's list.
    pub async fn stop(&self, agent: &str, url: &str, token: &str) -> Result<(), String> {
        let mut desk = self.desk.lock().await;
        let watched = desk.watches.get(url).into_iter();
        let mut watchers = watched.flat_map(|watched| &watched.watchers);
        if !watchers.any(|one| one.agent == agent && one.token == token) {
            return Err(OVER.into());
        }
        let left = self.leave(&mut desk, agent, HashSet::from([url.to_owned()]));
        left.await.map(drop)
    }

    /// The agent is gone, and its queue with it.
    pub async fn forget(&self, agent: &str) {
        let mut desk = self.desk.lock().await;
        if desk.is_closed {
            return;
        }
        let mut next = desk.watches.clone();
        next.leave(agent, |_| true);
        if let Err(error) = self.commit_if_new(&mut desk, next).await {
            tracing::warn!(
                error,
                agent,
                "what a former agent watches was not forgotten"
            );
        }
    }

    /// Ends the looks and hands all news over to the queues.
    pub async fn close(&self) {
        let mut desk = self.desk.lock().await;
        desk.is_closed = true;
        desk.looks.clear();
        let urls = desk.watches.due(None);
        for url in urls {
            self.send(&mut desk, &url).await;
        }
        self.save_the_rest(&mut desk);
        self.wake.notify_one();
    }

    fn elapsed(&self) -> Duration {
        self.start.elapsed()
    }

    /// The pull request at an address, if somebody watches it.
    fn known(&self, desk: &Desk, address: &str) -> Option<Found> {
        let address = address.trim();
        let mut tried = HashSet::new();
        let forges = desk.watches.all().iter().map(forge);
        let mut forges = forges.filter(|forge| tried.insert(*forge));
        let url = match desk.watches.get(address) {
            Some(known) => (forge(known), address.to_owned()),
            None => forges.find_map(|kind| {
                let url = self.sources.url(kind, address)?;
                let is_there = desk.watches.get(&url).is_some_and(|it| forge(it) == kind);
                is_there.then_some((kind, url))
            })?,
        };
        Some(Found {
            forge: url.0.to_owned(),
            url: url.1,
        })
    }

    fn looks_at<'a>(&self, desk: &'a mut Desk, forge: &str, url: &str) -> &'a mut Looks {
        let new = || Looks {
            series: Uuid::new_v4(),
            forge: forge.to_owned(),
            due: Some(self.elapsed() + FIRST),
            is_stale: true,
            failures: 0,
            stop: None,
            waiting: vec![],
        };
        desk.looks.entry(url.to_owned()).or_insert_with(new)
    }

    /// `first` is what the host said, if nobody watched the pull request before.
    async fn begin(
        &self,
        desk: &mut Desk,
        agent: &str,
        found: &Found,
        first: Option<Snapshot>,
    ) -> Result<Begun, String> {
        if desk.is_closed || !self.agents.is_active(agent.to_owned()).await {
            return Err("Agent is no longer active".into());
        }
        let Found { forge, url } = found;
        let known = desk.watches.get(url).map(|known| known.status.clone());
        let status = known.or_else(|| first.as_ref().map(|first| first.status.clone()));
        let status = status.ok_or("Change request observation ended")?;
        let subscribed = status.state == State::Open;
        if subscribed {
            let mut next = desk.watches.clone();
            let watcher = Watcher {
                agent: agent.to_owned(),
                started_at: Some(now()),
                token: Uuid::new_v4().to_string(),
            };
            next.watch(forge, url, first, watcher);
            if next != desk.watches {
                self.commit(desk, next).await?;
            }
        }
        Ok(Begun {
            url: url.clone(),
            status,
            subscribed,
            stale: desk.looks.get(url).is_none_or(|looks| looks.is_stale),
        })
    }

    /// Returns the first of the pull requests for which that makes a difference.
    async fn leave(
        &self,
        desk: &mut Desk,
        agent: &str,
        urls: HashSet<String>,
    ) -> Result<Option<String>, String> {
        let mut next = desk.watches.clone();
        let left = next.leave(agent, |url| urls.contains(url));
        self.commit_if_new(desk, next).await?;
        let taken = self.agents.take_back(agent.to_owned(), urls).await;
        Ok(left.or(taken))
    }

    async fn commit_if_new(&self, desk: &mut Desk, next: watches::Watches) -> Result<(), String> {
        if next == desk.watches && desk.is_saved {
            return Ok(());
        }
        self.commit(desk, next).await
    }

    /// Saves a change, and then lets it count.
    async fn commit(&self, desk: &mut Desk, next: watches::Watches) -> Result<(), String> {
        self.save(&next)?;
        desk.is_saved = true;
        let before = std::mem::replace(&mut desk.watches, next);
        let Desk { looks, watches, .. } = desk;
        looks.retain(|url, looks| watches.get(url).is_some() || !looks.waiting.is_empty());
        self.show(&before, watches).await;
        self.wake.notify_one();
        Ok(())
    }

    fn save(&self, watches: &watches::Watches) -> Result<(), String> {
        let text =
            serde_json::to_vec_pretty(&watches.saved()).map_err(|error| error.to_string())?;
        write_private(&self.file, text).map_err(|error| error.to_string())
    }

    /// Saves that news was sent, or tries it again if that failed. The news counts as sent in any case.
    fn save_the_rest(&self, desk: &mut Desk) {
        if desk.is_saved {
            return;
        }
        match self.save(&desk.watches) {
            Ok(()) => desk.is_saved = true,
            Err(error) => tracing::warn!(error, "what became of news was not saved"),
        }
    }

    /// Shows clients what agents watch, if that is not as before.
    async fn show(&self, before: &watches::Watches, after: &watches::Watches) {
        let watchers = before.all().iter().chain(after.all());
        let agents = watchers.flat_map(|watched| &watched.watchers);
        let agents: BTreeSet<_> = agents.map(|watcher| &watcher.agent).collect();
        for agent in agents {
            let all = self.watched_by(after, agent);
            if all != self.watched_by(before, agent) {
                self.agents.show(agent.clone(), all).await;
            }
        }
    }

    fn watched_by(&self, watches: &watches::Watches, agent: &str) -> Vec<Going> {
        let mut all: Vec<_> = watches
            .all()
            .iter()
            .filter_map(|watched| {
                let mut watchers = watched.watchers.iter();
                let watcher = watchers.find(|one| one.agent == agent)?;
                Some(Watch {
                    url: watched.url.clone(),
                    description: self.sources.describe(forge(watched), &watched.url),
                    since: watcher.started_at.clone().unwrap_or_default(),
                    token: watcher.token.clone(),
                })
            })
            .collect();
        all.sort_by(|a, b| a.since.cmp(&b.since));
        all.into_iter().map(Going::from).collect()
    }

    async fn restore(&self, desk: &mut Desk) {
        let saved = match self.read() {
            Ok(saved) => saved,
            Err(error) => {
                tracing::error!(error, "what agents watch cannot be read");
                desk.is_broken = true;
                return;
            }
        };
        for Saved {
            mut watched,
            pending_digest: digest,
        } in saved.clone()
        {
            let url = watched.url.clone();
            let kind = watched
                .forge
                .get_or_insert_with(|| {
                    // An older Paseo only had these two.
                    let kinds = [HostKind::GitHub, HostKind::GitLab].map(HostKind::id);
                    let mut fits = kinds.into_iter();
                    let fits = fits.find(|kind| self.sources.url(kind, &url).is_some());
                    fits.unwrap_or(kinds[0]).to_owned()
                })
                .clone();
            let mut watchers = std::mem::take(&mut watched.watchers);
            if watched.status.state != State::Open {
                watchers.clear();
            }
            for mut watcher in watchers {
                if self.agents.is_active(watcher.agent.clone()).await {
                    watcher.token = Uuid::new_v4().to_string();
                    watcher.started_at.get_or_insert_with(now);
                    watched.watchers.push(watcher);
                }
            }
            if let Some(mut digest) = digest {
                let mut recipients = vec![];
                for one in digest.recipients {
                    if !one.events.is_empty() && self.agents.is_active(one.agent.clone()).await {
                        recipients.push(one);
                    }
                }
                digest.recipients = recipients;
                if !digest.recipients.is_empty() {
                    desk.watches
                        .restore_digest(&watched, digest, self.elapsed());
                }
            }
            if watched.watchers.is_empty() {
                continue;
            }
            let is_known = self.sources.can_watch(&kind);
            if is_known {
                self.looks_at(desk, &kind, &url);
            } else {
                tracing::warn!(kind, url, "this pull request cannot be watched");
            }
            desk.watches.restore(watched, is_known);
        }
        for url in desk.watches.due(None) {
            self.send(desk, &url).await;
        }
        // As text, because the tokens are new.
        let text = |saved: &[Saved]| serde_json::to_string(saved).unwrap_or_default();
        desk.is_saved &= text(&desk.watches.saved()) == text(&saved);
        self.save_the_rest(desk);
        self.show(&watches::Watches::default(), &desk.watches).await;
    }

    fn read(&self) -> Result<Vec<Saved>, String> {
        let text = read_optional(&self.file).map_err(|error| error.to_string())?;
        let Some(text) = text else {
            return Ok(vec![]);
        };
        serde_json::from_str(&text).map_err(|error| error.to_string())
    }

    /// Hands the news about a pull request over to the queues of its agents. What does not get there is tried again.
    async fn send(&self, desk: &mut Desk, url: &str) {
        let Some(digest) = desk.watches.digest(url).cloned() else {
            return;
        };
        let count = digest.recipients.len();
        let mut failed = vec![];
        for one in &digest.recipients {
            let letter = Letter {
                id: digest.message(&one.agent),
                sender: Some(Sender::ChangeRequest(url.to_owned())),
                text: watches::text(url, &one.events),
            };
            if let Err(error) = self.agents.send(one.agent.clone(), letter).await {
                let agent = &one.agent;
                tracing::warn!(error, url, agent, "news was not delivered yet");
                failed.push(one.clone());
            }
        }
        if failed.len() < count {
            desk.is_saved = false;
        }
        let id = Uuid::new_v4().to_string();
        desk.watches.sent(url, failed, self.elapsed(), id);
    }

    /// Runs until the daemon ends.
    async fn work(self: Arc<Self>) {
        loop {
            let next = {
                let mut desk = self.desk.lock().await;
                if desk.is_closed {
                    return;
                }
                let urls = desk.watches.due(Some(self.elapsed()));
                if !urls.is_empty() {
                    for url in urls {
                        self.send(&mut desk, &url).await;
                    }
                    self.save_the_rest(&mut desk);
                }
                self.begin_looks(&mut desk)
            };
            tokio::select! {
                () = self.wake.notified() => {}
                () = sleep_until(self.start + next) => {}
            }
        }
    }

    /// Looks at everything that is due. Returns when there is more to do.
    fn begin_looks(self: &Arc<Self>, desk: &mut Desk) -> Duration {
        let now = self.elapsed();
        let mut next = desk.watches.next().unwrap_or(now + LATER);
        let mut due: HashMap<_, Vec<(Uuid, AskedRequest)>> = HashMap::new();
        for (url, looks) in &mut desk.looks {
            let Some(mut at) = looks.due else {
                continue;
            };
            let place = (looks.forge.clone(), self.sources.host(&looks.forge, url));
            let count = desk.asked.get(&place).copied().unwrap_or_default();
            let pace = self.sources.pace(&place.0, &place.1);
            let most = match pace {
                Pace::Together => 1,
                Pace::Apart(most) => most,
            };
            if count >= most {
                continue;
            }
            if let Some(pause) = self.sources.pause(&place.0, &place.1) {
                let left = pause.until.duration_since(Timestamp::now());
                at = at.max(now + Duration::try_from(left).unwrap_or_default());
            }
            if at > now {
                next = next.min(at);
                continue;
            }
            looks.due = None;
            let known = desk.watches.get(url);
            let asked = AskedRequest {
                url: url.clone(),
                known: known
                    .and_then(|known| known.revisions.clone())
                    .unwrap_or_default(),
                seen: known
                    .map(|known| known.seen.iter().cloned().collect())
                    .unwrap_or_default(),
            };
            let asked = (looks.series, asked);
            match pace {
                Pace::Together => due.entry(place).or_default().push(asked),
                Pace::Apart(_) => {
                    let (stop, stopped) = oneshot::channel();
                    looks.stop = Some(stop);
                    desk.asked.insert(place.clone(), count + 1);
                    tokio::spawn(Arc::clone(self).look(place, vec![asked], Some(stopped)));
                }
            }
        }
        for (place, asked) in due {
            desk.asked.insert(place.clone(), 1);
            tokio::spawn(Arc::clone(self).look(place, asked, None));
        }
        next
    }

    /// `stopped` ends when nobody needs the answers any more.
    async fn look(
        self: Arc<Self>,
        place: (String, String),
        asked: Vec<(Uuid, AskedRequest)>,
        stopped: Option<oneshot::Receiver<()>>,
    ) {
        let is_apart = stopped.is_some();
        let (series, asked): (Vec<_>, Vec<_>) = asked.into_iter().unzip();
        let (this, at) = (Arc::clone(&self), place.clone());
        let urls: Vec<_> = asked.iter().map(|one| one.url.clone()).collect();
        // In a task of its own, so that a mistake there does not end the looks.
        let mut looking =
            tokio::spawn(async move { this.sources.look(&at.0, &at.1, &asked).await });
        let stopped = async {
            match stopped {
                Some(stopped) => drop(stopped.await),
                None => std::future::pending().await,
            }
        };
        let answers = tokio::select! {
            answers = &mut looking => answers.unwrap_or_default(),
            () = stopped => {
                looking.abort();
                vec![]
            }
        };
        let answers = answers.into_iter().map(Some);
        let mut answers = answers.chain(std::iter::repeat_with(|| None));
        let mut desk = self.desk.lock().await;
        for (url, series) in urls.into_iter().zip(series) {
            let answer = answers.next().flatten();
            let nothing = || Err(Failure::Useless(format!("Could not read {url}.")));
            let answer = answer.unwrap_or_else(nothing);
            let is_seen = answer.is_ok();
            let is_busy = matches!(answer, Err(Failure::Busy { .. }));
            let is_current = |looks: &Looks| looks.series == series;
            if !desk.is_closed && desk.looks.get(&url).is_some_and(is_current) {
                self.hear(&mut desk, &url, answer).await;
            }
            let Some(looks) = desk.looks.get_mut(&url).filter(|looks| is_current(looks)) else {
                continue;
            };
            if !is_apart {
                looks.due = Some(aligned(self.elapsed() + BETWEEN));
                continue;
            }
            if is_seen {
                looks.failures = 0;
            } else if !is_busy {
                looks.failures += 1;
            }
            let times = 1 << looks.failures.saturating_sub(1).min(8);
            let wait = match is_busy {
                true => BETWEEN_APART,
                false => (BETWEEN_APART * times).min(LONGEST),
            };
            looks.due = Some(self.elapsed() + wait);
            looks.stop = None;
            // The others have their turn first.
            let last = desk.looks.len() - 1;
            if let Some(at) = desk.looks.get_index_of(&url) {
                desk.looks.move_index(at, last);
            }
        }
        match desk.asked.get_mut(&place) {
            Some(count) if *count > 1 => *count -= 1,
            _ => drop(desk.asked.remove(&place)),
        }
        self.wake.notify_one();
    }

    async fn hear(&self, desk: &mut Desk, url: &str, answer: Result<Snapshot, Failure>) {
        let is_watched = desk.watches.get(url).is_some();
        let snapshot = match answer {
            Ok(snapshot) => snapshot,
            Err(error) => {
                let Some(looks) = desk.looks.get_mut(url) else {
                    return;
                };
                let error = error.to_string();
                if !std::mem::replace(&mut looks.is_stale, true) {
                    tracing::warn!(error, url, "a watched pull request cannot be read");
                }
                if !is_watched {
                    for (_, answer) in std::mem::take(&mut looks.waiting) {
                        let _ = answer.send(Err(error.clone()));
                    }
                    desk.looks.shift_remove(url);
                }
                return;
            }
        };
        if is_watched {
            let is_late = desk.watches.is_overdue(url, self.elapsed());
            if is_late {
                self.send(desk, url).await;
                self.save_the_rest(desk);
            }
            let mut next = desk.watches.clone();
            let id = || Uuid::new_v4().to_string();
            next.see(url, &snapshot, is_late, self.elapsed(), id);
            if next != desk.watches
                && let Err(error) = self.commit(desk, next).await
            {
                tracing::warn!(error, url, "news about a pull request was not saved");
                return;
            }
        }
        let Some(looks) = desk.looks.get_mut(url) else {
            return;
        };
        looks.is_stale = false;
        let found = Found {
            forge: looks.forge.clone(),
            url: url.to_owned(),
        };
        for (agent, answer) in std::mem::take(&mut looks.waiting) {
            let first = Some(snapshot.clone());
            // It fails if the agent does not wait any more.
            let _ = answer.send(self.begin(desk, &agent, &found, first).await);
        }
        if desk.watches.get(url).is_none() {
            desk.looks.shift_remove(url);
        }
    }
}

fn forge(watched: &Watched) -> &str {
    watched.forge.as_deref().unwrap_or_default()
}

fn aligned(at: Duration) -> Duration {
    let steps = at.as_millis().div_ceil(STEP.as_millis());
    STEP * u32::try_from(steps).unwrap_or(u32::MAX)
}

#[cfg(test)]
mod tests;
