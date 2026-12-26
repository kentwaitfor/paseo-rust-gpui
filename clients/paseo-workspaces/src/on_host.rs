//! Ids together with the daemon that gave them.
//!
//! Two daemons can use the same id for an agent, and often have the same folders. So what is kept
//! over all daemons goes by an [`OnHost`], and an id alone doesn't pass for one:
//!
//! ```
//! # use std::collections::BTreeMap;
//! # use paseo_workspaces::{AgentId, AgentKey, HostId, OnHost};
//! # let host = HostId("one".to_owned());
//! let mut chats: BTreeMap<AgentKey, &str> = BTreeMap::new();
//! chats.insert(OnHost::new(host, AgentId::new("a")), "chat");
//! ```
//!
//! ```compile_fail,E0308
//! # use std::collections::BTreeMap;
//! # use paseo_workspaces::{AgentId, AgentKey, HostId, OnHost};
//! let mut chats: BTreeMap<AgentKey, &str> = BTreeMap::new();
//! chats.insert(AgentId::new("a"), "chat");
//! ```
//!
//! Neither does the id of something else:
//!
//! ```compile_fail,E0308
//! # use std::collections::BTreeMap;
//! # use paseo_workspaces::{AgentKey, HostId, OnHost, TerminalId};
//! # let host = HostId("one".to_owned());
//! let mut chats: BTreeMap<AgentKey, &str> = BTreeMap::new();
//! chats.insert(OnHost::new(host, TerminalId::new("a")), "chat");
//! ```

use std::fmt;

use paseo_client::subagents::SubagentKey;

use crate::key::{HostId, WorkspaceKey};
use crate::subagents::Parent;
use crate::tabs::Subject;

macro_rules! ids {
    ($($(#[$doc:meta])* $name:ident,)*) => {$(
        $(#[$doc])*
        #[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
        pub struct $name(String);

        impl $name {
            pub fn new(id: impl Into<String>) -> Self {
                Self(id.into())
            }

            /// As the daemon knows it.
            pub fn as_str(&self) -> &str {
                &self.0
            }
        }

        impl fmt::Display for $name {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str(&self.0)
            }
        }
    )*};
}

ids! {
    /// An agent, for the daemon that has it.
    AgentId,
    /// A terminal, for the daemon that has it.
    TerminalId,
    /// The path of a folder on the machine of a daemon. It is empty where a new workspace gets no
    /// project.
    Folder,
}

/// Something of a daemon, with that daemon.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct OnHost<T> {
    host: HostId,
    id: T,
}

pub type AgentKey = OnHost<AgentId>;
pub type TerminalKey = OnHost<TerminalId>;
pub type FolderKey = OnHost<Folder>;
/// What the provider of an agent started by itself.
pub type SubagentOnHost = OnHost<SubagentKey>;
/// Whose subagents are meant.
pub type ParentKey = OnHost<Parent>;

impl<T> OnHost<T> {
    pub fn new(host: HostId, id: T) -> Self {
        Self { host, id }
    }

    pub fn host(&self) -> &HostId {
        &self.host
    }

    /// Means something to [`Self::host`] only.
    pub fn id(&self) -> &T {
        &self.id
    }

    /// Something else of the same daemon.
    pub fn beside<U>(&self, id: U) -> OnHost<U> {
        OnHost::new(self.host.clone(), id)
    }
}

impl SubagentOnHost {
    /// The agent whose provider started it.
    pub fn agent(&self) -> AgentKey {
        OnHost::new(self.host.clone(), AgentId::new(&*self.id.agent))
    }
}

impl ParentKey {
    /// The agent itself, or the one that the subagent belongs to.
    pub fn agent(&self) -> AgentKey {
        OnHost::new(self.host.clone(), AgentId::new(self.id.agent()))
    }
}

impl WorkspaceKey {
    /// Something of the same daemon.
    pub fn beside<T>(&self, id: T) -> OnHost<T> {
        OnHost::new(self.host.clone(), id)
    }

    /// An agent of the same daemon, which may be in another workspace.
    pub fn agent(&self, id: impl Into<String>) -> AgentKey {
        self.beside(AgentId::new(id))
    }
}

/// A tab, over all workspaces. In the tabs of one workspace, the [`Subject`] is enough.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct TabKey {
    pub workspace: WorkspaceKey,
    pub subject: Subject,
}

impl TabKey {
    /// The agent whose chat it shows.
    pub fn agent(&self) -> Option<AgentKey> {
        match &self.subject {
            Subject::Agent(id) => Some(self.workspace.beside(AgentId::new(&**id))),
            _ => None,
        }
    }

    pub fn terminal(&self) -> Option<TerminalKey> {
        match &self.subject {
            Subject::Terminal(id) => Some(self.workspace.beside(TerminalId::new(&**id))),
            _ => None,
        }
    }

    pub fn subagent(&self) -> Option<SubagentOnHost> {
        match &self.subject {
            Subject::Subagent(key) => Some(self.workspace.beside(key.clone())),
            _ => None,
        }
    }

    /// Whose subagents it lists.
    pub fn parent(&self) -> Option<ParentKey> {
        let parent = match &self.subject {
            Subject::Agent(id) => Parent::Agent(id.clone()),
            Subject::Subagent(SubagentKey { agent, id }) => Parent::Subagent {
                agent: agent.clone(),
                id: id.clone(),
            },
            _ => return None,
        };
        Some(self.workspace.beside(parent))
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use super::*;

    fn tab(host: &str, subject: Subject) -> TabKey {
        let workspace = WorkspaceKey {
            host: HostId(host.to_owned()),
            id: "w".to_owned(),
        };
        TabKey { workspace, subject }
    }

    #[test]
    fn the_same_id_on_two_hosts_is_not_the_same() {
        let agent = |host| tab(host, Subject::Agent("a".to_owned()));
        let keys: BTreeSet<_> = [agent("one"), agent("two"), agent("one")]
            .iter()
            .filter_map(TabKey::agent)
            .collect();
        assert_eq!(keys.len(), 2);
        assert!(keys.iter().all(|key| key.id().as_str() == "a"));

        let folder = |host: &str| OnHost::new(HostId(host.to_owned()), Folder::new("/src"));
        assert_ne!(folder("one"), folder("two"));
        assert_eq!(folder("one"), folder("one"));
    }

    #[test]
    fn what_a_tab_shows_is_on_the_host_of_its_workspace() {
        let subagent = SubagentKey {
            agent: "a".to_owned(),
            id: "s".to_owned(),
        };
        let shown = tab("one", Subject::Subagent(subagent.clone()));
        let key = shown.subagent().unwrap();
        assert_eq!(key.host(), &shown.workspace.host);
        assert_eq!(key.id(), &subagent);
        assert_eq!(key.agent(), shown.workspace.beside(AgentId::new("a")));
        assert_eq!((shown.agent(), shown.terminal()), (None, None));
        let parent = shown.parent().unwrap();
        assert_eq!(parent.id().subagent(), Some("s"));
        assert_eq!(parent.agent(), key.agent());

        let shown = tab("two", Subject::Agent("a".to_owned()));
        assert_eq!(shown.parent().unwrap().agent(), shown.agent().unwrap());
        assert_eq!((shown.terminal(), shown.subagent()), (None, None));

        let shown = tab("two", Subject::Terminal("t".to_owned()));
        let key = shown.terminal().unwrap();
        assert_eq!((&*key.host().0, key.id().as_str()), ("two", "t"));
        assert_eq!((shown.agent(), shown.subagent()), (None, None));

        let draft = tab("one", Subject::Draft("d".to_owned()));
        assert_eq!((draft.agent(), draft.terminal()), (None, None));
        assert_eq!((draft.subagent(), draft.parent()), (None, None));
    }
}
