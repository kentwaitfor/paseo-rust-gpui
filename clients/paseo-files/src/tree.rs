//! The tree of all files of a workspace.

use std::collections::{BTreeSet, HashSet};
use std::mem::take;

use crate::entry::{Entry, Folders, Kind, Listing, Preferences};
use crate::path::{ROOT, is_hidden, is_within, moved};
use crate::walks::{Answer, Next, Request, Restore, Reveal, Target};
use crate::{DISCONNECTED, Link};

/// A change that a person asked for. After it, the folder that it is in is listed again before the
/// daemon's answer is told.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Change {
    Create {
        folder: String,
        name: String,
        kind: Kind,
    },
    Rename {
        path: String,
        name: String,
        kind: Kind,
    },
    Duplicate(String),
    Delete(String),
}

/// What has to happen now.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Wish {
    /// List a folder, and tell what became of it.
    List {
        request: Request,
        folder: String,
    },
    /// Forget all folders but these. Listings that are still on their way no longer count.
    ForgetAllBut(Vec<String>),
    Change(Change),
    Open(String),
    Complain(String),
    /// The files that a search found may have changed.
    SearchAgain,
    /// Show the tree and not what was searched for.
    EndSearch,
    /// Keep which folders are open.
    KeepOpen,
    /// Keep them.
    Prefer(Preferences),
}

/// A name that is being written.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Edit {
    Create {
        folder: String,
        kind: Kind,
    },
    Rename {
        path: String,
        name: String,
        kind: Kind,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Row {
    Entry {
        entry: Entry,
        depth: usize,
    },
    /// The name is being written there.
    Edit {
        edit: Edit,
        depth: usize,
    },
}

impl Row {
    pub fn path(&self) -> Option<&str> {
        match self {
            Self::Entry { entry, .. } => Some(&entry.path),
            Self::Edit { edit, .. } => match edit {
                Edit::Rename { path, .. } => Some(path),
                Edit::Create { .. } => None,
            },
        }
    }
}

/// Whether the folders that were open before are open again.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
enum Start {
    #[default]
    Needed,
    /// The workspace itself has to be listed first.
    Asked(Request),
    Done,
}

#[derive(Debug, Default)]
pub struct Tree {
    folders: Folders,
    link: Link,
    preferences: Preferences,
    open: BTreeSet<String>,
    selected: Option<String>,
    edit: Option<Edit>,
    start: Start,
    restores: Vec<Restore>,
    reveals: Vec<Reveal>,
    refresh: HashSet<Request>,
    /// The folder that was shown last, to go back to after a problem.
    visited: Option<String>,
    /// Where the tree has to scroll as soon as there is a row for it.
    goal: Option<String>,
    last_request: u64,
    wishes: Vec<Wish>,
}

impl Tree {
    pub fn new(open: impl IntoIterator<Item = String>, preferences: Preferences) -> Self {
        Self {
            open: open.into_iter().collect(),
            preferences,
            ..Self::default()
        }
    }

    /// What has to happen now. Each is told once.
    #[must_use]
    pub fn take_wishes(&mut self) -> Vec<Wish> {
        take(&mut self.wishes)
    }

    pub fn tell(&mut self, folders: Folders) {
        self.folders = folders;
    }

    pub fn tell_link(&mut self, link: Link) {
        let is_back = self.link != Link::Online && link == Link::Online;
        self.link = link;
        if is_back && self.folders.problem.is_some() {
            self.start = Start::Needed;
        }
        self.start();
    }

    /// What became of [`Wish::List`]. The folders have to be told before.
    pub fn listed(&mut self, request: Request, answer: &Answer) {
        self.refresh.remove(&request);
        if self.start == Start::Asked(request) {
            match answer {
                Answer::Listed(root) => {
                    self.start = Start::Done;
                    let hidden = self.preferences.shows_hidden;
                    self.restore(root, !hidden);
                }
                Answer::Failed => self.start = Start::Needed,
                Answer::Outdated => self.start = Start::Done,
            }
        }
        for mut restore in take(&mut self.restores) {
            match restore.hear(request, answer) {
                None => self.restores.push(restore),
                Some(level) => self.go_down(restore, &level),
            }
        }
        for mut reveal in take(&mut self.reveals) {
            if reveal.waits_for != Some(request) {
                self.reveals.push(reveal);
                continue;
            }
            match reveal.go_on(answer) {
                Next::List(next) => self.go_on(reveal, next),
                Next::Arrived(is_there) => {
                    self.open.extend(take(&mut reveal.way));
                    self.wishes.push(Wish::KeepOpen);
                    self.arrive(reveal.target, is_there);
                }
                Next::Lost => self.arrive(reveal.target, false),
            }
        }
    }

    fn list(&mut self, folder: &str) -> Request {
        self.last_request += 1;
        let request = Request(self.last_request);
        self.wishes.push(Wish::List {
            request,
            folder: folder.to_owned(),
        });
        request
    }

    fn start(&mut self) {
        if self.link == Link::Online && self.start == Start::Needed {
            self.start = Start::Asked(self.list(ROOT));
        }
    }

    fn set_open(&mut self, open: BTreeSet<String>) {
        if self.open != open {
            self.open = open;
            self.wishes.push(Wish::KeepOpen);
        }
    }

    fn restore(&mut self, root: &Listing, keeps_hidden: bool) {
        let shows_hidden = self.preferences.shows_hidden;
        let restore = Restore::new(self.open.clone(), shows_hidden, keeps_hidden);
        self.go_down(restore, std::slice::from_ref(root));
    }

    fn go_down(&mut self, mut restore: Restore, level: &[Listing]) {
        let next = match restore.is_outdated() {
            true => vec![],
            false => restore.descend(level),
        };
        if next.is_empty() {
            let open = restore.end(&self.open);
            return self.set_open(open);
        }
        let requests = next.into_iter().map(|path| (self.list(&path), path));
        let requests = requests.collect();
        restore.wait_for(requests);
        self.restores.push(restore);
    }

    /// Opens all folders above something, selects it, and scrolls to it.
    pub fn reveal(&mut self, target: Target) {
        // What is hidden can't be shown otherwise.
        if is_hidden(target.path()) && !self.preferences.shows_hidden {
            self.preferences.shows_hidden = true;
            self.wishes.push(Wish::Prefer(self.preferences));
        }
        let mut reveal = Reveal::new(target);
        if let Some(first) = reveal.first() {
            self.go_on(reveal, first);
        }
    }

    fn go_on(&mut self, mut reveal: Reveal, next: String) {
        reveal.waits_for = Some(self.list(&next));
        if matches!(reveal.target, Target::Folder { .. }) {
            self.visited = Some(next);
        }
        self.reveals.push(reveal);
    }

    fn arrive(&mut self, target: Target, is_there: bool) {
        let selects = match &target {
            Target::Folder { is_selected, .. } => {
                self.wishes.push(Wish::EndSearch);
                *is_selected && is_there
            }
            Target::Entry(_) if is_there => {
                self.wishes.push(Wish::EndSearch);
                true
            }
            Target::Entry(_) => {
                self.wishes
                    .push(Wish::Complain("File not found in Files".into()));
                false
            }
        };
        if selects {
            let path = target.path().to_owned();
            self.selected = Some(path.clone());
            self.goal = Some(path);
        }
    }

    /// The row to scroll to, if somebody asked for one and it is there. It is told once.
    pub fn take_goal(&mut self, rows: &[Row]) -> Option<usize> {
        let goal = self.goal.as_deref()?;
        let at = rows.iter().position(|row| row.path() == Some(goal))?;
        self.goal = None;
        Some(at)
    }

    /// Reads all open folders again, and forgets the others.
    pub fn refresh(&mut self) {
        let hidden = self.preferences.shows_hidden;
        let seen = self.open.iter().filter(|path| hidden || !is_hidden(path));
        let mut open: Vec<_> = seen.cloned().collect();
        if !open.iter().any(|path| path == ROOT) {
            open.insert(0, ROOT.to_owned());
        }
        self.wishes.push(Wish::ForgetAllBut(open.clone()));
        self.refresh = open.iter().map(|path| self.list(path)).collect();
        self.wishes.push(Wish::SearchAgain);
    }

    pub fn is_refreshing(&self) -> bool {
        !self.refresh.is_empty()
    }

    /// After a problem: reads the workspace again.
    pub fn retry(&mut self) {
        self.list(ROOT);
    }

    /// After a problem with something that is selected: goes on where it was before.
    pub fn go_back(&mut self) {
        self.selected = None;
        let folder = self.visited.clone();
        self.list(folder.as_deref().unwrap_or(ROOT));
    }

    pub const fn preferences(&self) -> Preferences {
        self.preferences
    }

    pub fn set_preferences(&mut self, preferences: Preferences) {
        let shows_more = preferences.shows_hidden && !self.preferences.shows_hidden;
        self.preferences = preferences;
        if shows_more && let Some(root) = self.folders.root().cloned() {
            self.restore(&root, false);
        }
        self.start();
    }

    pub fn sort_next(&mut self) {
        self.preferences.sort = self.preferences.sort.next();
        self.wishes.push(Wish::Prefer(self.preferences));
    }

    pub fn toggle_hidden(&mut self) {
        self.set_preferences(Preferences {
            shows_hidden: !self.preferences.shows_hidden,
            ..self.preferences
        });
        self.wishes.push(Wish::Prefer(self.preferences));
    }

    /// The folders that are open, to be kept.
    pub const fn open(&self) -> &BTreeSet<String> {
        &self.open
    }

    pub fn is_open(&self, folder: &str) -> bool {
        self.open.contains(folder)
    }

    pub fn is_loading(&self, folder: &str) -> bool {
        self.folders.loading.as_deref() == Some(folder)
    }

    /// Opens or closes a folder.
    pub fn toggle(&mut self, folder: &str) {
        if self.open.remove(folder) {
            self.wishes.push(Wish::KeepOpen);
        } else {
            self.open_folder(folder);
        }
        self.start();
    }

    fn open_folder(&mut self, folder: &str) {
        if self.open.insert(folder.to_owned()) {
            self.wishes.push(Wish::KeepOpen);
        }
        if !self.folders.known.contains_key(folder) {
            self.list(folder);
        }
    }

    /// Closes a folder and all in it.
    pub fn collapse(&mut self, folder: &str) {
        self.open.retain(|path| !is_within(path, folder));
        self.wishes.push(Wish::KeepOpen);
    }

    pub fn selected(&self) -> Option<&str> {
        self.selected.as_deref()
    }

    pub fn select(&mut self, path: &str) {
        self.selected = Some(path.to_owned());
    }

    pub const fn edit(&self) -> Option<&Edit> {
        self.edit.as_ref()
    }

    /// Makes room for the name of something new.
    pub fn create_in(&mut self, folder: &str, kind: Kind) {
        // The name is written in the tree.
        self.wishes.push(Wish::EndSearch);
        if folder != ROOT {
            self.open_folder(folder);
        }
        self.edit = Some(Edit::Create {
            folder: folder.to_owned(),
            kind,
        });
    }

    pub fn rename(&mut self, path: &str, kind: Kind) {
        self.edit = Some(Edit::Rename {
            path: path.to_owned(),
            name: path.rsplit('/').next().unwrap_or(path).to_owned(),
            kind,
        });
    }

    pub fn duplicate(&mut self, path: &str) {
        let change = Change::Duplicate(path.to_owned());
        self.wishes.push(Wish::Change(change));
    }

    /// Somebody already asked whether it is meant.
    pub fn delete(&mut self, path: &str) {
        self.wishes
            .push(Wish::Change(Change::Delete(path.to_owned())));
    }

    pub fn cancel_edit(&mut self) {
        self.edit = None;
    }

    /// The name is written. An empty one changes nothing.
    pub fn finish_edit(&mut self, name: &str) {
        let name = name.trim();
        let Some(edit) = self.edit.take().filter(|_| !name.is_empty()) else {
            return;
        };
        let name = name.to_owned();
        let change = match edit {
            Edit::Create { folder, kind } => Change::Create { folder, name, kind },
            Edit::Rename { name: old, .. } if old == name => return,
            Edit::Rename { path, kind, .. } => Change::Rename { path, name, kind },
        };
        self.wishes.push(Wish::Change(change));
    }

    /// What became of [`Wish::Change`]: where the thing is now, or why it failed if the daemon
    /// said so.
    pub fn changed(&mut self, change: &Change, result: Result<&str, Option<String>>) {
        let now = match result {
            Ok(now) => now,
            Err(problem) => {
                let problem = problem.unwrap_or_else(|| {
                    let what = match change {
                        Change::Create { .. } => "create",
                        Change::Rename { .. } => "rename",
                        Change::Duplicate(_) => "duplicate",
                        Change::Delete(_) => "delete",
                    };
                    format!("Failed to {what} entry")
                });
                return self.wishes.push(Wish::Complain(problem));
            }
        };
        match change {
            Change::Create { kind, .. } => {
                if *kind == Kind::File {
                    self.select(now);
                    self.wishes.push(Wish::Open(now.to_owned()));
                }
            }
            Change::Rename { path, kind, .. } => {
                self.wishes.push(Wish::SearchAgain);
                if *kind == Kind::Folder {
                    self.follow(path, now);
                }
                let selected = self.selected.as_deref();
                if let Some(selected) = selected.and_then(|own| moved(own, path, now)) {
                    if *kind == Kind::File {
                        self.wishes.push(Wish::Open(selected.clone()));
                    }
                    self.selected = Some(selected);
                }
            }
            Change::Duplicate(_) => {
                self.select(now);
                self.wishes.push(Wish::SearchAgain);
            }
            Change::Delete(path) => {
                self.selected.take_if(|selected| selected == path);
                self.wishes.push(Wish::SearchAgain);
            }
        }
    }

    /// The folders in a renamed one stay open.
    fn follow(&mut self, from: &str, to: &str) {
        let mut open = BTreeSet::new();
        for path in take(&mut self.open) {
            match moved(&path, from, to) {
                Some(moved) => {
                    self.list(&moved);
                    open.insert(moved);
                }
                None => {
                    open.insert(path);
                }
            }
        }
        self.open = open;
        self.wishes.push(Wish::KeepOpen);
    }

    /// Why there is no tree, if something went wrong.
    pub fn problem(&self) -> Option<&str> {
        let is_gone = self.link == Link::Offline && self.folders.root().is_none();
        let problem = self.folders.problem.as_deref();
        problem.or_else(|| is_gone.then_some(DISCONNECTED))
    }

    /// Whether [`Self::go_back`] helps.
    pub fn can_go_back(&self) -> bool {
        self.problem().is_some() && self.selected.is_some()
    }

    /// Nothing is known yet.
    pub fn is_starting(&self) -> bool {
        self.folders.root().is_none() && (self.link == Link::Connecting || self.is_loading(ROOT))
    }

    pub fn rows(&self) -> Vec<Row> {
        let mut rows = vec![];
        let below = |folder: &str, depth: usize| {
            let listing = self.folders.known.get(folder);
            let entries = listing.map(|listing| self.preferences.arrange(listing));
            let entries = entries.into_iter().flatten().rev();
            entries.map(move |entry| (entry, depth))
        };
        // The next row is the last one here.
        let mut rest: Vec<_> = below(ROOT, 0).collect();
        while let Some((entry, depth)) = rest.pop() {
            rows.push(match &self.edit {
                Some(edit @ Edit::Rename { path, .. }) if *path == entry.path => Row::Edit {
                    edit: edit.clone(),
                    depth,
                },
                _ => Row::Entry {
                    entry: entry.clone(),
                    depth,
                },
            });
            if entry.kind == Kind::Folder && self.is_open(&entry.path) {
                rest.extend(below(&entry.path, depth + 1));
            }
        }
        if let Some(edit @ Edit::Create { folder, .. }) = &self.edit {
            let above = rows.iter().enumerate().find_map(|(at, row)| match row {
                Row::Entry { entry, depth } if entry.path == *folder => Some((at + 1, depth + 1)),
                _ => None,
            });
            let (at, depth) = above.unwrap_or_default();
            let edit = edit.clone();
            rows.insert(at, Row::Edit { edit, depth });
        }
        rows
    }
}
