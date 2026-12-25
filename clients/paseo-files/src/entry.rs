//! What is in a folder, and in which order it is shown.

use std::cmp::Reverse;
use std::collections::HashMap;
use std::sync::Arc;

use crate::path::ROOT;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Kind {
    File,
    Folder,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    pub name: String,
    /// From the workspace on.
    pub path: String,
    pub kind: Kind,
    pub size: u64,
    /// In milliseconds since 1970.
    pub modified: i64,
}

/// What is in one folder.
pub type Listing = Arc<[Entry]>;

/// What the daemon told of a workspace so far.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Folders {
    /// By their paths.
    pub known: HashMap<String, Listing>,
    /// The folder that was asked for last, while there is no answer.
    pub loading: Option<String>,
    /// Why the last one could not be read.
    pub problem: Option<String>,
}

impl Folders {
    pub(crate) fn root(&self) -> Option<&Listing> {
        self.known.get(ROOT)
    }
}

/// Folders always come before files.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub enum Sort {
    #[default]
    Name,
    /// The latest first.
    Modified,
    /// The largest first.
    Size,
}

impl Sort {
    pub fn label(self) -> &'static str {
        match self {
            Self::Name => "Name",
            Self::Modified => "Modified",
            Self::Size => "Size",
        }
    }

    #[must_use]
    pub fn next(self) -> Self {
        match self {
            Self::Name => Self::Modified,
            Self::Modified => Self::Size,
            Self::Size => Self::Name,
        }
    }

    /// What does not differ stays as the daemon told it.
    fn sort(self, entries: &mut [&Entry]) {
        entries.sort_by(|one, two| {
            let kinds = (one.kind == Kind::File).cmp(&(two.kind == Kind::File));
            kinds.then_with(|| match self {
                Self::Name => paseo_collation::by_language(&one.name, &two.name),
                Self::Modified => Reverse(one.modified).cmp(&Reverse(two.modified)),
                Self::Size => Reverse(one.size).cmp(&Reverse(two.size)),
            })
        });
    }
}

/// How a person likes to see files, in every workspace.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Preferences {
    pub sort: Sort,
    /// Also those whose names begin with a dot.
    pub shows_hidden: bool,
}

impl Default for Preferences {
    fn default() -> Self {
        Self {
            sort: Sort::default(),
            shows_hidden: true,
        }
    }
}

impl Preferences {
    pub(crate) fn seen(self, listing: &[Entry]) -> impl Iterator<Item = &Entry> {
        let all = listing.iter();
        all.filter(move |entry| self.shows_hidden || !entry.name.starts_with('.'))
    }

    pub(crate) fn arrange(self, listing: &[Entry]) -> Vec<&Entry> {
        let mut seen: Vec<_> = self.seen(listing).collect();
        self.sort.sort(&mut seen);
        seen
    }
}
