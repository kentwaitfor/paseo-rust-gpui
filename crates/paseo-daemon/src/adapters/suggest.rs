//! Looks for files and folders on the disk while somebody types.

use std::collections::HashSet;
use std::fs;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;
use std::vec::IntoIter;

use paseo_core::names::by_language;
use paseo_core::suggestions::{Area, Query, Rank, below, holds, is_open, resolved};

use super::git;

/// How long a client waits. Whatever is found by then is the answer, because a disk of another
/// machine may never answer.
const PATIENCE: Duration = Duration::from_secs(5);
const DEEPEST: usize = 12;
const MOST_ENTRIES: usize = 20_000;
/// After so many entries in the user's home, a clear match ends the search.
const ENOUGH_ENTRIES: usize = 5_000;

pub struct Asked {
    pub folder: String,
    pub typed: String,
    pub area: Area,
    pub files: bool,
    pub folders: bool,
    /// Only paths that end with what is typed.
    pub by_end: bool,
    pub limit: usize,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Found {
    /// From the folder in a workspace, and else from the disk's root.
    pub path: String,
    pub is_folder: bool,
}

/// What a search has so far.
#[derive(Default)]
struct Results {
    exact: Option<Found>,
    ranked: Vec<(Rank, Found)>,
}

pub async fn search(asked: Asked) -> Vec<Found> {
    let results = Arc::new(Mutex::new(Results::default()));
    let stop = Arc::new(AtomicBool::new(false));
    let limit = asked.limit;
    let work = async {
        let ignored = match asked.area {
            Area::Workspace => git::ignored(&asked.folder).await,
            Area::Home => vec![],
        };
        let (results, stop) = (Arc::clone(&results), Arc::clone(&stop));
        let search = move || look(asked, &ignored, &results, &stop);
        if let Err(error) = tokio::task::spawn_blocking(search).await {
            tracing::error!(%error, "a search for files broke off");
        }
    };
    let _ = tokio::time::timeout(PATIENCE, work).await;
    stop.store(true, Ordering::Relaxed);
    let results = std::mem::take(&mut *results.lock().unwrap_or_else(PoisonError::into_inner));
    results.best(limit)
}

impl Results {
    fn best(mut self, limit: usize) -> Vec<Found> {
        self.ranked.sort_by(|(a, left), (b, right)| {
            let order = a.cmp(b).then(right.is_folder.cmp(&left.is_folder));
            order.then_with(|| by_language(&left.path, &right.path))
        });
        let ranked = self.ranked.into_iter().map(|(_, found)| found);
        let mut seen = HashSet::new();
        let all = self.exact.into_iter().chain(ranked);
        all.filter(|one| seen.insert(one.clone()))
            .take(limit)
            .collect()
    }
}

fn look(asked: Asked, ignored: &[String], results: &Mutex<Results>, stop: &AtomicBool) {
    let named = resolved("/", &asked.folder);
    let Some(root) = real(&named).filter(|root| Path::new(root).is_dir()) else {
        return;
    };
    let Some(query) = Query::new(&asked.typed, &root, &named, asked.area) else {
        return;
    };
    if !asked.files && !asked.folders {
        return;
    }
    // A program that cannot ask for permission would wait forever in some folders below this one.
    let library = (asked.area == Area::Home && cfg!(target_os = "macos"))
        .then(|| real(&resolved(&root, "Library")))
        .flatten();
    let search = Search {
        ignored: ignored.iter().map(|path| resolved(&root, path)).collect(),
        library,
        root,
        query,
        asked,
        results,
        stop,
    };
    let is_place = search.query.is_path && search.asked.area == Area::Home;
    if search.query.opens || is_place || (search.query.is_path && search.asked.by_end) {
        let exact = search.exact();
        let is_enough = exact.is_some() && search.asked.limit == 1;
        search.results().exact = exact;
        if is_enough {
            return;
        }
    }
    if search.query.opens || (search.query.is_path && search.query.whole.is_empty()) {
        return search.children();
    }
    let parent = &search.query.parent;
    let start = (is_place && !parent.is_empty()).then(|| search.place(parent));
    match start.flatten() {
        Some(start) if search.is_in_library(&start.real) => search.children(),
        Some(start) => search.tree(start),
        None => search.tree(Folder {
            shown: search.root.clone(),
            real: search.root.clone(),
        }),
    }
}

struct Folder {
    /// The path as the user sees it, perhaps through links.
    shown: String,
    real: String,
}

struct Entry {
    name: String,
    at: Folder,
    is_folder: bool,
}

struct Search<'a> {
    asked: Asked,
    query: Query,
    root: String,
    /// What Git leaves out.
    ignored: HashSet<String>,
    library: Option<String>,
    results: &'a Mutex<Results>,
    stop: &'a AtomicBool,
}

impl Search<'_> {
    fn results(&self) -> std::sync::MutexGuard<'_, Results> {
        self.results.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn is_over(&self) -> bool {
        self.stop.load(Ordering::Relaxed)
    }

    fn found(&self, path: &str, is_folder: bool) -> Found {
        let path = match self.asked.area {
            Area::Workspace => below(&self.root, path),
            Area::Home => path,
        };
        Found {
            path: path.into(),
            is_folder,
        }
    }

    /// Finds a path below the root. Links may not lead out of it.
    fn place(&self, path: &str) -> Option<Folder> {
        let shown = resolved(&self.root, path);
        let real = real(&shown).filter(|real| holds(&self.root, real))?;
        Some(Folder {
            shown: as_on_disk(&shown, &real),
            real,
        })
    }

    /// The very path that was typed. It counts also if Git ignores it.
    fn exact(&self) -> Option<Found> {
        if self.query.whole.is_empty() {
            return None;
        }
        let place = self.place(&self.query.whole)?;
        let about = fs::metadata(&place.real).ok()?;
        let wanted = match about.is_dir() {
            true => self.asked.folders,
            false => about.is_file() && self.asked.files,
        };
        wanted.then(|| self.found(&place.shown, about.is_dir()))
    }

    /// Looks into one folder only.
    fn children(&self) {
        let Some(parent) = self.place(&self.query.parent) else {
            return;
        };
        if self.is_ignored(&parent.real) {
            return;
        }
        // Somebody who types this folder wants to see it.
        let in_library = self.is_in_library(&parent.real);
        for name in names(&parent.real) {
            if self.is_over() {
                return;
            }
            if let Some(entry) = self.entry(&parent, name, in_library) {
                self.suggest(&entry);
            }
        }
    }

    /// Looks everywhere below a folder. Each folder gets its turn, so that a large one does not
    /// hide its neighbours.
    fn tree(&self, start: Folder) {
        let mut seen = HashSet::from([start.real.clone()]);
        let mut rounds = Rounds::new(start, 1);
        let mut is_clear = false;
        for count in 1..=MOST_ENTRIES {
            let Some(entry) = rounds.next(self, &mut seen) else {
                return;
            };
            is_clear |= self.suggest(&entry);
            let is_enough = self.asked.area == Area::Home && count >= ENOUGH_ENTRIES;
            if self.is_over() || (is_enough && is_clear) {
                return;
            }
        }
    }

    /// Whether this is a clear match.
    fn suggest(&self, entry: &Entry) -> bool {
        let is_wanted = match entry.is_folder {
            true => self.asked.folders,
            false => self.asked.files,
        };
        if entry.name.starts_with('.') || !is_wanted {
            return false;
        }
        let path = below(&self.root, &entry.at.shown);
        if self.asked.by_end && !self.query.whole.is_empty() && !self.query.ends(path) {
            return false;
        }
        let Some(rank) = self.query.rank(path, self.asked.area == Area::Home) else {
            return false;
        };
        let is_clear = self.query.is_clear(&rank);
        let found = self.found(&entry.at.shown, entry.is_folder);
        self.results().ranked.push((rank, found));
        is_clear
    }

    /// `None` for what a search does not show.
    fn entry(&self, parent: &Folder, name: Name, in_library: bool) -> Option<Entry> {
        let mut real_path = join(&parent.real, &name.name);
        let is_folder = match name.kind {
            Kind::Folder => true,
            Kind::File => false,
            Kind::Link => {
                real_path = real(&real_path).filter(|real| holds(&self.root, real))?;
                let about = fs::metadata(&real_path).ok()?;
                if !about.is_dir() && !about.is_file() {
                    return None;
                }
                about.is_dir()
            }
        };
        let is_link = matches!(name.kind, Kind::Link);
        // Only a link gets here without going through the folders above.
        let is_hidden = match is_link {
            true => self.is_ignored(&real_path) || (!in_library && self.is_in_library(&real_path)),
            false => {
                self.ignored.contains(&real_path)
                    || (!in_library && self.library.as_ref() == Some(&real_path))
            }
        };
        let is_wanted = is_folder || self.asked.files;
        if is_hidden || !is_wanted || !is_open(&name.name, is_folder, self.asked.area) {
            return None;
        }
        Some(Entry {
            at: Folder {
                shown: join(&parent.shown, &name.name),
                real: real_path,
            },
            name: name.name,
            is_folder,
        })
    }

    fn is_in_library(&self, path: &str) -> bool {
        self.library.as_ref().is_some_and(|one| holds(one, path))
    }

    fn is_ignored(&self, path: &str) -> bool {
        let mut folders = Path::new(path).ancestors().map_while(Path::to_str);
        !self.ignored.is_empty()
            && folders
                .by_ref()
                .take_while(|one| *one != self.root && holds(&self.root, one))
                .any(|one| self.ignored.contains(one))
    }
}

/// The entries below a folder, one of each of its branches in turn.
struct Rounds {
    parent: Folder,
    depth: usize,
    /// Read when the first turn comes.
    children: Option<IntoIter<Name>>,
    now: IntoIter<Branch>,
    later: Vec<Branch>,
}

struct Branch {
    rest: Option<Box<Rounds>>,
}

impl Rounds {
    fn new(parent: Folder, depth: usize) -> Self {
        Self {
            parent,
            depth,
            children: None,
            now: vec![].into_iter(),
            later: vec![],
        }
    }

    fn next(&mut self, search: &Search, seen: &mut HashSet<String>) -> Option<Entry> {
        loop {
            if search.is_over() {
                return None;
            }
            let real = &self.parent.real;
            let children = self.children.get_or_insert_with(|| names(real).into_iter());
            if let Some(name) = children.next() {
                let Some(entry) = search.entry(&self.parent, name, false) else {
                    continue;
                };
                let goes_on = entry.is_folder && self.depth < DEEPEST;
                self.later.push(Branch {
                    rest: goes_on.then(|| {
                        let at = Folder {
                            shown: entry.at.shown.clone(),
                            real: entry.at.real.clone(),
                        };
                        Box::new(Self::new(at, self.depth + 1))
                    }),
                });
                return Some(entry);
            }
            let Some(mut branch) = self.now.next() else {
                if self.later.is_empty() {
                    return None;
                }
                self.now = std::mem::take(&mut self.later).into_iter();
                continue;
            };
            if let Some(entry) = branch.next(search, seen) {
                self.later.push(branch);
                return Some(entry);
            }
        }
    }
}

impl Branch {
    fn next(&mut self, search: &Search, seen: &mut HashSet<String>) -> Option<Entry> {
        let rest = self.rest.as_mut()?;
        // Links can lead to a folder twice.
        if rest.children.is_none() && !seen.insert(rest.parent.real.clone()) {
            self.rest = None;
            return None;
        }
        rest.next(search, seen)
    }
}

struct Name {
    name: String,
    kind: Kind,
}

enum Kind {
    File,
    Folder,
    Link,
}

/// What is in a folder. One that cannot be read is empty.
fn names(folder: &str) -> Vec<Name> {
    let Ok(entries) = fs::read_dir(folder) else {
        return vec![];
    };
    let entries = entries.filter_map(|entry| {
        let entry = entry.ok()?;
        let kind = entry.file_type().ok()?;
        let kind = match () {
            () if kind.is_symlink() => Kind::Link,
            () if kind.is_dir() => Kind::Folder,
            () if kind.is_file() => Kind::File,
            () => return None,
        };
        let name = entry.file_name().into_string().ok()?;
        Some(Name { name, kind })
    });
    let mut names: Vec<_> = entries.collect();
    names.sort_by(|a, b| by_language(&a.name, &b.name));
    names
}

fn join(folder: &str, name: &str) -> String {
    format!("{}/{name}", folder.trim_end_matches('/'))
}

fn real(path: &str) -> Option<String> {
    fs::canonicalize(path)
        .ok()?
        .into_os_string()
        .into_string()
        .ok()
}

/// A path with its letters as on a disk that takes capital and small letters for the same. If it
/// goes through a link, it stays as it is.
fn as_on_disk(shown: &str, real: &str) -> String {
    let differ = Path::new(shown)
        .ancestors()
        .zip(Path::new(real).ancestors());
    let mut differ = differ.take_while(|(shown, real)| shown != real);
    let is_link = |path: &Path| fs::symlink_metadata(path).map_or(true, |one| one.is_symlink());
    let is_same = shown.to_lowercase() == real.to_lowercase();
    if is_same && !differ.any(|(shown, _)| is_link(shown)) {
        real.into()
    } else {
        shown.into()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::adapters::files::TestFolder;

    async fn find(folder: &str, typed: &str, area: Area) -> Vec<String> {
        let asked = Asked {
            folder: folder.into(),
            typed: typed.into(),
            area,
            files: area == Area::Workspace,
            folders: true,
            by_end: false,
            limit: 30,
        };
        search(asked)
            .await
            .into_iter()
            .map(|one| one.path)
            .collect()
    }

    fn make(folder: &TestFolder, files: &[&str]) -> String {
        for file in files {
            let path = folder.0.join(file);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, "").unwrap();
        }
        real(folder.0.to_str().unwrap()).unwrap()
    }

    #[tokio::test]
    async fn a_workspace_shows_its_top_and_finds_names_below() {
        let test = TestFolder::new();
        let files = [
            "README.md",
            "src/a/read.rs",
            "node_modules/read.js",
            ".x/read",
        ];
        let folder = make(&test, &files);
        std::os::unix::fs::symlink("/etc", test.0.join("read-out")).unwrap();
        std::os::unix::fs::symlink("..", test.0.join("src/round")).unwrap();
        let find = |typed| find(&folder, typed, Area::Workspace);
        assert_eq!(find("").await, ["src", "README.md"]);
        let found = find("read").await;
        assert_eq!(found[..2], ["README.md", "src/a/read.rs"]);
        assert!(found.iter().all(|path| !path.contains("node_modules")));
        assert!(!found.contains(&"read-out".to_owned()));
        assert_eq!(find("a/re").await[0], "src/a/read.rs");
        assert_eq!(find("nothing").await, [""; 0]);
    }

    #[tokio::test]
    async fn in_the_home_a_typed_folder_is_opened() {
        let test = TestFolder::new();
        let files = ["dev/paseo/x", "dev/other/x", "docs/paseo-notes/x"];
        let home = make(&test, &files);
        let find = |typed| find(&home, typed, Area::Home);
        let full = |name: &str| format!("{home}/{name}");
        assert_eq!(find("").await, [""; 0]);
        assert_eq!(find("~").await, [full("dev"), full("docs")]);
        assert_eq!(find("~/dev/pa").await, [full("dev/paseo")]);
        assert_eq!(find("~/dev").await[0], full("dev"));
        assert_eq!(
            find("paseo").await,
            [full("dev/paseo"), full("docs/paseo-notes")]
        );
    }
}
