use std::rc::Rc;

use crate::{ArchivedAgent, LatestWorkspace};

/// A workspace on one of the hosts.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Place<H> {
    pub host: H,
    pub workspace: String,
}

/// A connected host, and what it can do.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Host<H> {
    pub id: H,
    pub workspaces: Lists,
    /// It lists the archived agents of a workspace.
    pub lists_agents: bool,
    /// It tells what was archived last without being asked.
    pub tells_latest: bool,
}

/// How to find the archived workspaces of a host.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Lists {
    Workspaces,
    /// An older host only searches in all agents that it ever had.
    History,
    Nothing,
}

/// What a host archived last, with the latest first.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Latest<T> {
    pub rows: Vec<T>,
    /// It has no more than these.
    pub is_all: bool,
}

/// What the app knows about its hosts right now.
pub trait Known<H> {
    /// Those that are connected.
    fn hosts(&self) -> Vec<Host<H>>;
    /// `None` until the host has told it.
    fn latest_workspaces(&self, host: &H) -> Option<Rc<Latest<LatestWorkspace<H>>>>;
    fn latest_agents(&self, place: &Place<H>) -> Option<Rc<Latest<Rc<ArchivedAgent<H>>>>>;
    /// Whether the workspace is not archived.
    fn has_workspace(&self, place: &Place<H>) -> bool;
    fn has_agent(&self, host: &H, agent: &str) -> bool;
    /// Whether the user did not start the workspace.
    fn is_in_background(&self, place: &Place<H>) -> bool;
}
