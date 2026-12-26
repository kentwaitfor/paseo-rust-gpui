//! What is kept for each daemon.
//!
//! A [`ByHost`] gives out what belongs to a daemon only to somebody who says which one is meant. Who
//! has the key of an agent, a terminal or a folder gets the right daemon together with the id that
//! this daemon knows:
//!
//! ```
//! # use paseo_workspaces::{AgentId, ByHost, HostId, OnHost};
//! let (one, two) = (HostId("one".to_owned()), HostId("two".to_owned()));
//! let mut daemons = ByHost::default();
//! daemons.insert(one.clone(), "the first");
//! daemons.insert(two.clone(), "the second");
//! let agent = OnHost::new(two, AgentId::new("a"));
//! let (daemon, id) = daemons.of(&agent).unwrap();
//! assert_eq!((*daemon, id.as_str()), ("the second", "a"));
//! ```
//!
//! An id alone gets none:
//!
//! ```compile_fail,E0308
//! # use paseo_workspaces::{AgentId, ByHost};
//! let daemons = ByHost::<&str>::default();
//! daemons.of(&AgentId::new("a"));
//! ```

use std::collections::BTreeMap;

use crate::key::{HostId, WorkspaceKey};
use crate::on_host::OnHost;

/// Something for each daemon that is there, in the order of their ids.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ByHost<S>(BTreeMap<HostId, S>);

impl<S> Default for ByHost<S> {
    fn default() -> Self {
        Self(BTreeMap::new())
    }
}

impl<S> ByHost<S> {
    /// Gives back what was there for this daemon before.
    pub fn insert(&mut self, host: HostId, own: S) -> Option<S> {
        self.0.insert(host, own)
    }

    pub fn remove(&mut self, host: &HostId) -> Option<S> {
        self.0.remove(host)
    }

    pub fn at(&self, host: &HostId) -> Option<&S> {
        self.0.get(host)
    }

    pub fn at_mut(&mut self, host: &HostId) -> Option<&mut S> {
        self.0.get_mut(host)
    }

    /// What belongs to its daemon, and its id there.
    pub fn of<'a, T>(&'a self, key: &'a OnHost<T>) -> Option<(&'a S, &'a T)> {
        Some((self.at(key.host())?, key.id()))
    }

    pub fn of_mut<'a, T>(&'a mut self, key: &'a OnHost<T>) -> Option<(&'a mut S, &'a T)> {
        Some((self.at_mut(key.host())?, key.id()))
    }

    /// The same for a workspace.
    pub fn of_workspace<'a>(&'a self, key: &'a WorkspaceKey) -> Option<(&'a S, &'a str)> {
        Some((self.at(&key.host)?, &key.id))
    }

    pub fn of_workspace_mut<'a>(
        &'a mut self,
        key: &'a WorkspaceKey,
    ) -> Option<(&'a mut S, &'a str)> {
        Some((self.at_mut(&key.host)?, &key.id))
    }

    pub fn iter(&self) -> impl Iterator<Item = (&HostId, &S)> {
        self.0.iter()
    }

    pub fn iter_mut(&mut self) -> impl Iterator<Item = (&HostId, &mut S)> {
        self.0.iter_mut()
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    pub fn len(&self) -> usize {
        self.0.len()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::on_host::{AgentId, Folder};

    fn host(name: &str) -> HostId {
        HostId(name.to_owned())
    }

    #[test]
    fn a_key_leads_to_its_own_daemon() {
        let mut all = ByHost::default();
        all.insert(host("one"), vec!["one"]);
        all.insert(host("two"), vec!["two"]);
        let on = |name| OnHost::new(host(name), AgentId::new("a"));
        let (own, id) = all
            .of(&on("one"))
            .map(|(own, id)| (own.clone(), id.clone()))
            .unwrap();
        assert_eq!((own, id.as_str()), (vec!["one"], "a"));

        let folder = on("two").beside(Folder::new("/src"));
        let (own, path) = all.of_mut(&folder).unwrap();
        own.push(if path.as_str() == "/src" {
            "changed"
        } else {
            ""
        });
        assert_eq!(all.at(&host("two")).unwrap(), &["two", "changed"]);
        assert_eq!(all.at(&host("one")).unwrap(), &["one"], "the other stays");

        let workspace = WorkspaceKey {
            host: host("two"),
            id: "w".to_owned(),
        };
        let (own, id) = all.of_workspace(&workspace).unwrap();
        assert_eq!((own.len(), id), (2, "w"));
    }

    #[test]
    fn nothing_takes_the_place_of_a_daemon_that_is_gone() {
        let mut all = ByHost::default();
        all.insert(host("one"), 1);
        all.insert(host("two"), 2);
        assert_eq!(all.remove(&host("one")), Some(1));
        let key = OnHost::new(host("one"), AgentId::new("a"));
        assert_eq!(all.of(&key), None);
        assert_eq!(all.of_mut(&key), None);
        assert_eq!(all.len(), 1);
        assert_eq!(all.insert(host("two"), 3), Some(2));
    }
}
