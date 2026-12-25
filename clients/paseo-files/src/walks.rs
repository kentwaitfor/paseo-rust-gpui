//! What takes several listings, one after the other or level by level.

use std::collections::{BTreeSet, VecDeque};

use crate::entry::{Entry, Kind, Listing, Preferences};
use crate::path::{is_hidden, parent, way_to};

/// One listing that was asked for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Request(pub(crate) u64);

/// What became of a listing.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Answer {
    Listed(Listing),
    Failed,
    /// Everything was asked for again meanwhile, so the answer no longer counts.
    Outdated,
}

/// What shall be seen in the tree.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Target {
    /// What is in a folder. It can also be selected.
    Folder { path: String, is_selected: bool },
    /// A file or folder. It is selected.
    Entry(String),
}

impl Target {
    pub(crate) fn path(&self) -> &str {
        match self {
            Self::Folder { path, .. } | Self::Entry(path) => path,
        }
    }

    /// The folder that has to be open.
    pub(crate) fn folder(&self) -> &str {
        match self {
            Self::Folder { path, .. } => path,
            Self::Entry(path) => parent(path),
        }
    }
}

/// Goes down to something that shall be seen.
#[derive(Debug)]
pub(crate) struct Reveal {
    pub target: Target,
    /// The folders on the way.
    pub way: Vec<String>,
    rest: VecDeque<String>,
    pub waits_for: Option<Request>,
}

pub(crate) enum Next {
    List(String),
    /// Whether the target is there.
    Arrived(bool),
    Lost,
}

impl Reveal {
    pub fn new(target: Target) -> Self {
        let way = way_to(target.folder());
        Self {
            target,
            rest: way.clone().into(),
            way,
            waits_for: None,
        }
    }

    pub fn first(&mut self) -> Option<String> {
        self.rest.pop_front()
    }

    pub fn go_on(&mut self, answer: &Answer) -> Next {
        let Answer::Listed(listing) = answer else {
            return Next::Lost;
        };
        if let Some(next) = self.rest.pop_front() {
            return Next::List(next);
        }
        Next::Arrived(match &self.target {
            Target::Folder { .. } => true,
            Target::Entry(path) => listing.iter().any(|entry| entry.path == *path),
        })
    }
}

/// How deep folders are opened again.
const DEEPEST: usize = 5;

/// Opens the folders again that were open before, level by level.
#[derive(Debug)]
pub(crate) struct Restore {
    wanted: BTreeSet<String>,
    shows_hidden: bool,
    /// Hidden ones stay open for the time when they are seen.
    keeps_hidden: bool,
    depth: usize,
    waits_for: Vec<(Request, String)>,
    level: Vec<Listing>,
    asked: BTreeSet<String>,
    open: BTreeSet<String>,
    is_outdated: bool,
}

impl Restore {
    pub fn new(wanted: BTreeSet<String>, shows_hidden: bool, keeps_hidden: bool) -> Self {
        let root = BTreeSet::from([crate::ROOT.to_owned()]);
        Self {
            wanted,
            shows_hidden,
            keeps_hidden,
            depth: 0,
            waits_for: vec![],
            level: vec![],
            asked: root.clone(),
            open: root,
            is_outdated: false,
        }
    }

    /// The folders of the next level that were open. There is nothing more to do if there are none.
    pub fn descend(&mut self, listings: &[Listing]) -> Vec<String> {
        self.depth += 1;
        if self.depth > DEEPEST {
            return vec![];
        }
        let preferences = Preferences {
            shows_hidden: self.shows_hidden,
            ..Preferences::default()
        };
        let entries = listings
            .iter()
            .flat_map(|listing| preferences.seen(listing));
        let wanted = entries.filter(|entry| {
            let is_open = entry.kind == Kind::Folder && self.wanted.contains(&entry.path);
            is_open && self.asked.insert(entry.path.clone())
        });
        wanted.map(|entry: &Entry| entry.path.clone()).collect()
    }

    pub fn wait_for(&mut self, requests: Vec<(Request, String)>) {
        self.waits_for = requests;
    }

    /// The listings of a whole level, once all of them are there.
    pub fn hear(&mut self, request: Request, answer: &Answer) -> Option<Vec<Listing>> {
        let at = self.waits_for.iter().position(|(own, _)| *own == request)?;
        let (_, path) = self.waits_for.remove(at);
        match answer {
            Answer::Listed(listing) => {
                self.open.insert(path);
                self.level.push(listing.clone());
            }
            Answer::Failed => {}
            Answer::Outdated => self.is_outdated = true,
        }
        let is_done = self.waits_for.is_empty();
        is_done.then(|| std::mem::take(&mut self.level))
    }

    pub const fn is_outdated(&self) -> bool {
        self.is_outdated
    }

    /// What is open in the end. What a person opened or closed meanwhile counts more.
    pub fn end(mut self, now: &BTreeSet<String>) -> BTreeSet<String> {
        if self.is_outdated {
            return now.clone();
        }
        if self.keeps_hidden {
            let hidden = self.wanted.iter().filter(|path| is_hidden(path));
            self.open.extend(hidden.cloned());
        }
        self.open
            .retain(|path| now.contains(path) || !self.wanted.contains(path));
        self.open.extend(now.difference(&self.wanted).cloned());
        self.open
    }
}
