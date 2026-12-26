//! Putting things of the list elsewhere by hand.

use std::collections::BTreeSet;

use crate::arrangement::{Arrangement, Order};
use crate::key::{ProjectKey, WorkspaceKey};

/// What can be put in another order, with nothing else in between.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Sequence {
    Pinned,
    Projects,
    /// In this project.
    Workspaces(ProjectKey),
}

/// The new order of what the user sees of a [`Sequence`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Reordered {
    Pinned(Vec<WorkspaceKey>),
    Projects(Vec<ProjectKey>),
    Workspaces(ProjectKey, Vec<WorkspaceKey>),
}

impl Arrangement {
    /// What the user does not see now comes after the rest.
    pub fn reorder(&mut self, new: Reordered) {
        let Order {
            projects,
            pinned,
            workspaces,
        } = &mut self.order;
        match new {
            Reordered::Pinned(visible) => put_first(pinned, visible),
            Reordered::Projects(visible) => put_first(projects, visible),
            Reordered::Workspaces(project, visible) => {
                put_first(workspaces.entry(project).or_default(), visible);
            }
        }
    }
}

fn put_first<K: Ord + Clone>(order: &mut Vec<K>, visible: Vec<K>) {
    let named: BTreeSet<_> = visible.iter().cloned().collect();
    let is_there = |key: &&K| named.contains(*key);
    if order.iter().filter(is_there).eq(&visible) {
        return;
    }
    order.retain(|key| !named.contains(key));
    order.splice(..0, visible);
}

#[cfg(test)]
mod tests {
    use super::*;

    /// As Paseo's `hasVisibleOrderChanged` and `mergeWithRemainder` do it.
    #[test]
    fn what_is_hidden_goes_to_the_end_if_something_moved() {
        for (order, visible, after) in [
            ("abcde", "ca", "cabde"),
            ("abcde", "ad", "abcde"),
            ("abcde", "edcba", "edcba"),
            ("ab", "xb", "xba"),
            ("", "ba", "ba"),
            ("ab", "", "ab"),
        ] {
            let mut order: Vec<_> = order.chars().collect();
            put_first(&mut order, visible.chars().collect());
            assert_eq!(order.into_iter().collect::<String>(), after);
        }
    }

    #[test]
    fn each_sequence_has_its_own_order() {
        let keys = |ids: [&str; 2]| {
            ids.map(|id| WorkspaceKey {
                host: crate::HostId("host".into()),
                id: id.into(),
            })
            .to_vec()
        };
        let project = |name: &str| ProjectKey(name.into());
        let mut own = Arrangement::default();
        own.reorder(Reordered::Pinned(keys(["b", "a"])));
        own.reorder(Reordered::Projects(vec![project("y"), project("x")]));
        own.reorder(Reordered::Workspaces(project("x"), keys(["d", "c"])));
        assert_eq!(own.order.pinned, keys(["b", "a"]));
        assert_eq!(own.order.projects, [project("y"), project("x")]);
        assert_eq!(own.order.workspaces[&project("x")], keys(["d", "c"]));
        assert_eq!(own.order.workspaces.len(), 1);
    }
}
