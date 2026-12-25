//! What is kept on the disk, so that the client has something to show at once.
//!
//! This decides what to write and what has to go, without any storage. Everything here can be lost:
//! the daemon has it all. So what does not read any more is thrown away, and a daemon whose rows
//! take too much room goes as a whole, the one that was written longest ago first.
//!
//! The places say from where on the client asks for changes. So they must never be there without the
//! rows that they go with. Once the rows of a daemon had to go, only a whole directory brings them
//! back.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use paseo_protocol::{CreationSnapshotWorkspace, WorkspaceProjectDescriptorPayload};

use crate::chat::KeptChat;
use crate::chats::OpenChat;
use crate::directory::{Agent, KeptAgent, OpenTurn, Places};

/// The form of the rows. Raise it whenever an older row would read as something wrong. The store
/// then starts anew.
pub const FORM: u32 = 1;
/// The most bytes that all rows may take.
pub const LIMIT: usize = 32 * 1024 * 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Kind {
    Agent,
    Workspace,
    Project,
    Chat,
    /// Up to where the directory is known. There is one per daemon.
    Places,
}

impl Kind {
    pub const DIRECTORY: [Self; 4] = [Self::Agent, Self::Workspace, Self::Project, Self::Places];

    #[must_use]
    pub fn name(self) -> &'static str {
        match self {
            Self::Agent => "agent",
            Self::Workspace => "workspace",
            Self::Project => "project",
            Self::Chat => "chat",
            Self::Places => "places",
        }
    }

    #[must_use]
    pub fn named(name: &str) -> Option<Self> {
        let mut all = Self::DIRECTORY.into_iter().chain([Self::Chat]);
        all.find(|kind| kind.name() == name)
    }
}

/// Names one row.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Key {
    /// The ID of the daemon.
    pub host: Arc<str>,
    pub kind: Kind,
    pub id: String,
}

impl Key {
    #[must_use]
    pub fn new(host: &Arc<str>, kind: Kind, id: &str) -> Self {
        Self {
            host: host.clone(),
            kind,
            id: id.into(),
        }
    }

    #[must_use]
    pub fn places(host: &Arc<str>) -> Self {
        Self::new(host, Kind::Places, "")
    }
}

/// What a row has. It becomes text only when it is written, because it can change often before.
#[derive(Debug, Clone)]
pub enum Content {
    Agent(Arc<Agent>),
    Workspace(Arc<CreationSnapshotWorkspace>),
    Project(Arc<WorkspaceProjectDescriptorPayload>),
    Chat {
        open: Arc<OpenChat>,
        /// The turn that runs, or that the rows may miss the end of.
        unsettled: Option<OpenTurn>,
    },
    Places(Places),
}

impl Content {
    fn text(&self, id: &str) -> String {
        let text = match self {
            Self::Agent(agent) => serde_json::to_string(&KeptAgent::of(agent)),
            Self::Workspace(workspace) => serde_json::to_string(&CreationSnapshotWorkspace {
                activity_at: None,
                ..(**workspace).clone()
            }),
            Self::Project(project) => serde_json::to_string(&**project),
            Self::Chat { open, unsettled } => serde_json::to_string(&KeptChat::of(
                id,
                &open.chat,
                open.is_synced,
                open.has_older,
                unsettled.clone(),
            )),
            Self::Places(places) => serde_json::to_string(places),
        };
        text.expect("all of it can be JSON")
    }
}

/// What changed in the directory of a daemon since it was last kept.
#[derive(Debug, Default)]
pub struct DirectoryNews {
    /// The rows are all there is, so anything else that was kept goes.
    pub is_whole: bool,
    pub puts: Vec<(Kind, String, Content)>,
    pub deletes: Vec<(Kind, String)>,
}

/// What to write at once, all of it or nothing.
#[derive(Debug)]
pub struct Write {
    /// All rows of these daemons go first.
    pub drops: BTreeSet<Arc<str>>,
    pub deletes: Vec<Key>,
    pub puts: Vec<(Key, String)>,
    /// The puts have the whole directory of these daemons. Any other row of it goes.
    pub whole: BTreeSet<Arc<str>>,
    evicted: BTreeSet<Arc<str>>,
    from: Waiting,
}

impl Write {
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.drops.is_empty() && self.deletes.is_empty() && self.puts.is_empty()
    }
}

#[derive(Debug, Default)]
struct Waiting {
    puts: BTreeMap<Key, Content>,
    deletes: BTreeSet<Key>,
    /// Their whole directory is new, so older rows of it go.
    whole: BTreeSet<Arc<str>>,
    drops: BTreeSet<Arc<str>>,
}

/// The rows of a daemon in the store, with how many bytes each takes.
type Sizes = BTreeMap<(Kind, String), usize>;

#[derive(Debug)]
pub struct Cache {
    limit: usize,
    hosts: BTreeSet<Arc<str>>,
    stored: BTreeMap<Arc<str>, Sizes>,
    /// The daemon that was written last is the last one.
    order: Vec<Arc<str>>,
    /// Their directory had to go. Only a whole one brings it back.
    evicted: BTreeSet<Arc<str>>,
    waiting: Waiting,
}

impl Cache {
    /// `index` has the size of every row in the store.
    #[must_use]
    pub fn new(limit: usize, index: impl IntoIterator<Item = (Key, usize)>) -> Self {
        let mut stored: BTreeMap<Arc<str>, Sizes> = BTreeMap::new();
        for (key, bytes) in index {
            let rows = stored.entry(key.host).or_default();
            rows.insert((key.kind, key.id), bytes);
        }
        Self {
            limit,
            hosts: BTreeSet::new(),
            order: stored.keys().cloned().collect(),
            stored,
            evicted: BTreeSet::new(),
            waiting: Waiting::default(),
        }
    }

    /// The daemons that the client knows. Nothing is kept of any other.
    pub fn set_hosts(&mut self, hosts: BTreeSet<Arc<str>>) {
        let known = self.hosts.iter().chain(self.stored.keys());
        let gone: BTreeSet<_> = known.filter(|one| !hosts.contains(*one)).cloned().collect();
        self.hosts = hosts;
        self.waiting.puts.retain(|key, _| !gone.contains(&key.host));
        self.waiting.deletes.retain(|key| !gone.contains(&key.host));
        for host in gone {
            self.waiting.whole.remove(&host);
            self.evicted.remove(&host);
            self.waiting.drops.insert(host);
        }
    }

    #[must_use]
    pub fn knows(&self, host: &str) -> bool {
        self.hosts.contains(host)
    }

    pub fn put(&mut self, key: Key, content: Content) {
        if self.knows(&key.host) {
            self.waiting.deletes.remove(&key);
            self.waiting.puts.insert(key, content);
        }
    }

    pub fn delete(&mut self, key: Key) {
        if self.knows(&key.host) {
            self.waiting.puts.remove(&key);
            self.waiting.deletes.insert(key);
        }
    }

    /// Takes what [`Directory::take_unkept`](crate::directory::Directory::take_unkept) gives.
    pub fn follow(&mut self, host: &Arc<str>, news: DirectoryNews) {
        let puts =
            (news.puts.into_iter()).map(|(kind, id, content)| (Key::new(host, kind, &id), content));
        if news.is_whole {
            return self.replace_directory(host, puts);
        }
        for (key, content) in puts {
            self.put(key, content);
        }
        for (kind, id) in news.deletes {
            self.delete(Key::new(host, kind, &id));
        }
    }

    /// Takes a whole directory, in place of all that was there. Chats stay.
    fn replace_directory(
        &mut self,
        host: &Arc<str>,
        rows: impl IntoIterator<Item = (Key, Content)>,
    ) {
        if !self.knows(host) {
            return;
        }
        let stays = |key: &Key| key.host != *host || key.kind == Kind::Chat;
        self.waiting.puts.retain(|key, _| stays(key));
        self.waiting.deletes.retain(stays);
        self.waiting.whole.insert(host.clone());
        for (key, content) in rows {
            self.put(key, content);
        }
    }

    /// Removes the rows of a daemon that did not read, together with the places that they go with.
    pub fn mend(&mut self, host: &Arc<str>, kept: &KeptDirectory, broken: Vec<Key>) {
        if broken.is_empty() {
            return;
        }
        let has_places = broken.iter().all(|key| key.kind != Kind::Places);
        for key in broken {
            self.delete(key);
        }
        if has_places {
            self.put(Key::places(host), Content::Places(kept.places.clone()));
        }
    }

    #[must_use]
    pub fn has_waiting(&self) -> bool {
        let Waiting {
            puts,
            deletes,
            whole,
            drops,
        } = &self.waiting;
        !(puts.is_empty() && deletes.is_empty() && whole.is_empty() && drops.is_empty())
    }

    /// Whether what the store has of a daemon is not the newest.
    #[must_use]
    pub fn has_waiting_of(&self, host: &str) -> bool {
        let own = &self.waiting;
        own.whole.contains(host)
            || own.drops.contains(host)
            || own
                .puts
                .keys()
                .chain(&own.deletes)
                .any(|key| *key.host == *host)
    }

    /// Everything that waits, for the store. Then call [`Cache::written`] or [`Cache::failed`].
    pub fn next_write(&mut self) -> Write {
        let from = std::mem::take(&mut self.waiting);
        // What came before its daemon had to go would now be without the rest of the directory.
        let fits = |key: &&Key| {
            key.kind == Kind::Chat
                || !self.evicted.contains(&key.host)
                || from.whole.contains(&key.host)
        };
        let puts: Vec<_> = from
            .puts
            .iter()
            .filter(|(key, _)| fits(key))
            .map(|(key, content)| (key.clone(), content.text(&key.id)))
            .collect();
        let mut deletes: BTreeSet<Key> = from.deletes.iter().filter(fits).cloned().collect();
        for host in &from.whole {
            for (kind, id) in self.stored.get(host).into_iter().flat_map(BTreeMap::keys) {
                let key = Key::new(host, *kind, id);
                if *kind != Kind::Chat && !from.puts.contains_key(&key) {
                    deletes.insert(key);
                }
            }
        }
        let evicted = self.too_much(&from.drops, &puts, &deletes);
        let stays = |key: &Key| !evicted.contains(&key.host);
        Write {
            drops: from
                .drops
                .iter()
                .chain(
                    evicted
                        .iter()
                        .filter(|host| self.stored.contains_key(*host)),
                )
                .cloned()
                .collect(),
            deletes: deletes.into_iter().filter(stays).collect(),
            puts: puts.into_iter().filter(|(key, _)| stays(key)).collect(),
            whole: from.whole.difference(&evicted).cloned().collect(),
            evicted,
            from,
        }
    }

    /// The daemons that have to go to keep below the limit after this. It can be the one that is
    /// written now.
    fn too_much(
        &self,
        drops: &BTreeSet<Arc<str>>,
        puts: &[(Key, String)],
        deletes: &BTreeSet<Key>,
    ) -> BTreeSet<Arc<str>> {
        let sizes = |rows: &Sizes| rows.values().sum::<usize>();
        let mut after: BTreeMap<_, _> = (self.stored.iter())
            .filter(|(host, _)| !drops.contains(*host))
            .map(|(host, rows)| (host.clone(), sizes(rows)))
            .collect();
        let mut touched = vec![];
        let size_of = |key: &Key| {
            let rows = self
                .stored
                .get(&key.host)
                .filter(|_| !drops.contains(&key.host));
            let size = rows.and_then(|rows| rows.get(&(key.kind, key.id.clone())));
            size.copied().unwrap_or(0)
        };
        for key in deletes {
            *after.entry(key.host.clone()).or_default() -= size_of(key);
            touched.push(&key.host);
        }
        for (key, text) in puts {
            let bytes = after.entry(key.host.clone()).or_default();
            *bytes = *bytes + text.len() - size_of(key);
            touched.push(&key.host);
        }
        let others = self.order.iter().filter(|host| !touched.contains(host));
        let mut total: usize = after.values().sum();
        let mut evicted = BTreeSet::new();
        for host in others.chain(touched.iter().copied()) {
            if total <= self.limit {
                break;
            }
            total -= after.remove(host).unwrap_or(0);
            evicted.insert(host.clone());
        }
        evicted
    }

    /// The store has it. What it did not take has to be gone from the puts and the deletes.
    pub fn written(&mut self, write: Write) {
        for host in &write.drops {
            self.stored.remove(host);
            self.order.retain(|one| one != host);
        }
        for host in &write.whole {
            self.evicted.remove(host);
        }
        self.evicted.extend(write.evicted);
        let mut touched = BTreeSet::new();
        for key in write.deletes {
            if let Some(rows) = self.stored.get_mut(&key.host) {
                rows.remove(&(key.kind, key.id));
            }
            touched.insert(key.host);
        }
        for (key, text) in write.puts {
            let rows = self.stored.entry(key.host.clone()).or_default();
            rows.insert((key.kind, key.id), text.len());
            touched.insert(key.host);
        }
        self.order.retain(|host| !touched.contains(host));
        for host in touched {
            if self.stored.get(&host).is_some_and(|rows| !rows.is_empty()) {
                self.order.push(host);
            } else {
                self.stored.remove(&host);
            }
        }
    }

    /// The store has nothing of it. It waits again, except where something newer does.
    pub fn failed(&mut self, write: Write) {
        let Waiting {
            puts,
            deletes,
            whole,
            drops,
        } = write.from;
        let newer = std::mem::take(&mut self.waiting);
        let is_old = |key: &Key| {
            self.hosts.contains(&key.host)
                && !(key.kind != Kind::Chat && newer.whole.contains(&key.host))
                && !newer.puts.contains_key(key)
                && !newer.deletes.contains(key)
        };
        let puts: Vec<_> = puts.into_iter().filter(|(key, _)| is_old(key)).collect();
        let deletes: Vec<_> = deletes.into_iter().filter(is_old).collect();
        let whole = whole.into_iter().filter(|host| self.hosts.contains(host));
        let whole = newer.whole.iter().cloned().chain(whole).collect();
        self.waiting = Waiting {
            whole,
            drops: newer.drops.into_iter().chain(drops).collect(),
            puts: newer.puts.into_iter().chain(puts).collect(),
            deletes: newer.deletes.into_iter().chain(deletes).collect(),
        };
    }
}

/// The directory as it was kept.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct KeptDirectory {
    pub(crate) agents: Vec<KeptAgent>,
    pub(crate) workspaces: Vec<CreationSnapshotWorkspace>,
    pub(crate) projects: Vec<WorkspaceProjectDescriptorPayload>,
    pub(crate) places: Places,
}

impl KeptDirectory {
    /// Reads the rows, and says which of them did not read. For their kind, the client has to ask for
    /// everything again.
    #[must_use]
    pub fn read(rows: &[(Key, String)]) -> (Self, Vec<Key>) {
        let mut kept = Self::default();
        let mut broken = vec![];
        for (key, text) in rows {
            let is_read = match key.kind {
                Kind::Agent => read(text, &mut kept.agents, |one| one.said.id == key.id),
                Kind::Workspace => read(text, &mut kept.workspaces, |one| one.id == key.id),
                Kind::Project => read(text, &mut kept.projects, |one| one.project_id == key.id),
                Kind::Places => serde_json::from_str(text)
                    .map(|places| kept.places = places)
                    .is_ok(),
                Kind::Chat => true,
            };
            if !is_read {
                broken.push(key.clone());
            }
        }
        for key in &broken {
            kept.places.forget(key.kind);
        }
        (kept, broken)
    }
}

fn read<T: serde::de::DeserializeOwned>(
    text: &str,
    to: &mut Vec<T>,
    is_right: impl Fn(&T) -> bool,
) -> bool {
    match serde_json::from_str::<T>(text) {
        Ok(one) if is_right(&one) => {
            to.push(one);
            true
        }
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A project whose row is about this long.
    fn project(id: &str, bytes: usize) -> Content {
        let project = serde_json::json!({
            "projectId": id, "projectDisplayName": "x".repeat(bytes), "projectRootPath": "/p",
            "projectKind": "git",
        });
        Content::Project(Arc::new(serde_json::from_value(project).unwrap()))
    }

    fn chat() -> Content {
        Content::Chat {
            open: Arc::default(),
            unsettled: None,
        }
    }

    struct Rig {
        cache: Cache,
        rows: BTreeMap<Key, String>,
    }

    impl Rig {
        fn new(limit: usize) -> Self {
            let mut cache = Cache::new(limit, []);
            cache.set_hosts(["a", "b", "c"].map(Arc::from).into());
            Self {
                cache,
                rows: BTreeMap::new(),
            }
        }

        fn whole(&mut self, host: &str, bytes: usize) {
            let host = Arc::from(host);
            let rows = [
                (Key::new(&host, Kind::Project, "p"), project("p", bytes)),
                (Key::places(&host), Content::Places(Places::default())),
            ];
            self.cache.replace_directory(&host, rows);
            self.write();
        }

        fn write(&mut self) {
            let write = self.cache.next_write();
            self.rows
                .retain(|key, _| !write.drops.contains(&key.host) && !write.deletes.contains(key));
            self.rows.extend(write.puts.iter().cloned());
            self.cache.written(write);
            // The books are right.
            let sizes = self
                .rows
                .iter()
                .map(|(key, text)| (key.clone(), text.len()));
            assert_eq!(self.cache.stored, Cache::new(0, sizes).stored);
        }

        fn names(&self) -> Vec<String> {
            let name = |key: &Key| format!("{} {} {}", key.host, key.kind.name(), key.id);
            self.rows
                .keys()
                .map(|key| name(key).trim().to_owned())
                .collect()
        }
    }

    fn key(host: &str, kind: Kind, id: &str) -> Key {
        Key::new(&Arc::from(host), kind, id)
    }

    #[test]
    fn a_whole_directory_takes_the_place_of_the_old_one() {
        let mut rig = Rig::new(10_000);
        rig.cache
            .put(key("a", Kind::Project, "old"), project("old", 1));
        rig.cache.put(key("a", Kind::Chat, "x"), chat());
        rig.write();
        rig.whole("a", 1);
        assert_eq!(rig.names(), ["a project p", "a chat x", "a places"]);
    }

    #[test]
    fn the_daemon_that_was_written_longest_ago_goes_first() {
        let mut rig = Rig::new(2_600);
        rig.whole("a", 1_000);
        rig.whole("b", 1_000);
        rig.cache.put(key("a", Kind::Chat, "x"), chat());
        rig.write();
        rig.whole("c", 1_000);
        assert_eq!(
            rig.names(),
            [
                "a project p",
                "a chat x",
                "a places",
                "c project p",
                "c places"
            ]
        );
    }

    #[test]
    fn only_a_whole_directory_comes_back() {
        let mut rig = Rig::new(1_500);
        rig.whole("a", 1_000);
        rig.whole("b", 1_000);
        rig.cache.put(key("a", Kind::Project, "q"), project("q", 1));
        rig.cache
            .put(Key::places(&"a".into()), Content::Places(Places::default()));
        rig.cache.put(key("a", Kind::Chat, "x"), chat());
        rig.write();
        assert_eq!(rig.names(), ["a chat x", "b project p", "b places"]);
        rig.whole("a", 100);
        assert_eq!(rig.names().len(), 5);
    }

    #[test]
    fn one_that_is_too_large_is_not_kept() {
        let mut rig = Rig::new(500);
        rig.whole("a", 1_000);
        assert!(rig.names().is_empty());
    }

    #[test]
    fn what_failed_waits_again_unless_something_newer_does() {
        let mut rig = Rig::new(10_000);
        for id in ["one", "two", "three"] {
            rig.cache.put(key("a", Kind::Project, id), project(id, 1));
        }
        let write = rig.cache.next_write();
        assert!(!rig.cache.has_waiting());
        rig.cache.delete(key("a", Kind::Project, "two"));
        rig.cache
            .put(key("a", Kind::Project, "three"), project("three", 77));
        rig.cache.failed(write);
        assert!(rig.cache.has_waiting_of("a") && !rig.cache.has_waiting_of("b"));
        rig.write();
        assert_eq!(rig.names(), ["a project one", "a project three"]);
        assert!(rig.rows[&key("a", Kind::Project, "three")].contains(&"x".repeat(77)));
    }

    #[test]
    fn nothing_is_kept_of_a_daemon_that_is_gone() {
        let mut rig = Rig::new(10_000);
        rig.whole("a", 1);
        rig.whole("b", 1);
        rig.cache.put(key("a", Kind::Chat, "x"), chat());
        rig.cache.set_hosts(["b"].map(Arc::from).into());
        rig.cache.put(key("a", Kind::Chat, "y"), chat());
        rig.write();
        assert_eq!(rig.names(), ["b project p", "b places"]);
    }

    #[test]
    fn a_broken_row_costs_the_place_of_its_kind() {
        let mut places = Places::default();
        places.set_for_test();
        let host = "a".into();
        let rows = [
            (
                Key::new(&host, Kind::Project, "p"),
                project("p", 1).text("p"),
            ),
            (
                Key::new(&host, Kind::Project, "q"),
                project("p", 1).text("q"),
            ),
            (Key::places(&host), Content::Places(places.clone()).text("")),
        ];
        let (kept, broken) = KeptDirectory::read(&rows);
        assert_eq!(broken, [rows[1].0.clone()]);
        assert_eq!(kept.projects.len(), 1);
        places.forget(Kind::Project);
        assert_eq!(kept.places, places);
        assert_ne!(places, Places::default());
    }
}
