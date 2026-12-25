use std::fmt::Debug;
use std::rc::Rc;

use crate::{Entry, SublistName};

/// What the app that has a command center uses for these.
pub trait App: Debug + Clone + Eq {
    /// Names a workspace on any host.
    type Key: Debug + Clone + Eq;
    /// Something to do.
    type Action: Debug + Clone + Eq;
    type Icon: Debug + Clone + Eq;
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Workspace<T: App> {
    pub key: T::Key,
    pub title: String,
    /// The host, the project and the branch. People find it by them, too.
    pub subtitle: String,
    pub change_request: Option<u64>,
    /// When something last happened, or when it was archived, in milliseconds since 1970.
    pub active_at: Option<i64>,
    /// The latest one first.
    pub agents: Vec<Rc<Agent>>,
    /// Not started by the user.
    pub background: bool,
}

/// An agent that one finds a workspace by.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Agent {
    pub id: String,
    pub title: String,
    pub provider: String,
}

/// A workspace that was found.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Hit<T: App> {
    pub workspace: Rc<Workspace<T>>,
    /// The agent that fits better than the workspace itself. The row shows and opens it.
    pub through: Option<Rc<Agent>>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ArchivedAgent<T: App> {
    pub workspace: T::Key,
    pub id: String,
    pub provider: String,
    pub title: String,
    pub archived_at: i64,
}

/// Something in the archive.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Archived<T: App> {
    Agent(Rc<ArchivedAgent<T>>),
    Workspace(Hit<T>),
}

/// A row that shows the rest of the archive. Choosing it leaves the command center open.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ShowAll {
    /// In the tab "Archived".
    Workspaces,
    /// In the same place.
    Agents,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Row<T: App> {
    Workspace(Hit<T>),
    Archived(Archived<T>),
    /// By its path in the workspace, with `/` between the folders.
    File(Rc<str>),
    Entry(Rc<Entry<T>>),
    ShowAll(ShowAll),
}

/// Which row it is, whatever else about it changes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RowId<T: App> {
    Workspace(T::Key),
    Agent(T::Key, String),
    File(Rc<str>),
    Entry(String),
    ShowAll(ShowAll),
}

impl<T: App> Workspace<T> {
    pub(crate) fn itself(self: &Rc<Self>) -> Hit<T> {
        Hit {
            workspace: self.clone(),
            through: None,
        }
    }
}

impl<T: App> Row<T> {
    pub fn id(&self) -> RowId<T> {
        match self {
            Self::Workspace(hit) | Self::Archived(Archived::Workspace(hit)) => {
                RowId::Workspace(hit.workspace.key.clone())
            }
            Self::Archived(Archived::Agent(agent)) => {
                RowId::Agent(agent.workspace.clone(), agent.id.clone())
            }
            Self::File(path) => RowId::File(path.clone()),
            Self::Entry(entry) => RowId::Entry(entry.id.clone()),
            Self::ShowAll(what) => RowId::ShowAll(*what),
        }
    }

    /// The list that choosing it opens inside the command center.
    pub fn opens(&self) -> Option<SublistName> {
        match self {
            Self::Entry(entry) => entry.opens().map(|list| list.name),
            _ => None,
        }
    }
}
