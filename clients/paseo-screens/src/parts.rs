//! What goes with the next message of a workspace, whichever chat sends it, such as a comment on its
//! pull request. As in Paseo, it is gone when the app ends.

use std::collections::BTreeMap;
use std::rc::Rc;

use gpui::Context;
use paseo_attachments::{Item, Part};
use paseo_workspaces::WorkspaceKey;

use crate::screens::Screens;

#[derive(Default)]
pub(crate) struct Attached(BTreeMap<WorkspaceKey, Rc<[Part]>>);

impl Attached {
    /// One that is there already comes last again.
    fn add(&mut self, workspace: &WorkspaceKey, part: &Part) {
        let there = self.0.entry(workspace.clone()).or_default();
        let others = there.iter().filter(|other| other.key != part.key);
        *there = others.chain([part]).cloned().collect();
    }

    /// As in Paseo, it leaves all workspaces that have it.
    fn forget(&mut self, keys: &[String]) {
        for there in self.0.values_mut() {
            if there.iter().any(|part| keys.contains(&part.key)) {
                let stays = |part: &&Part| !keys.contains(&part.key);
                *there = there.iter().filter(stays).cloned().collect();
            }
        }
    }
}

/// The keys of the parts among these.
pub(crate) fn keys(items: &[Item]) -> Vec<String> {
    let key = |item: &Item| match item {
        Item::Part(part) => Some(part.key.clone()),
        _ => None,
    };
    items.iter().filter_map(key).collect()
}

impl Screens {
    /// Those of the open workspace.
    pub(crate) fn parts(&self) -> Rc<[Part]> {
        let workspace = self.selected.as_ref();
        let own = workspace.and_then(|key| self.attached.0.get(key));
        own.cloned().unwrap_or_default()
    }

    pub(crate) fn attach_parts(
        &mut self,
        workspace: &WorkspaceKey,
        parts: &[Part],
        cx: &mut Context<Self>,
    ) {
        for part in parts {
            self.attached.add(workspace, part);
        }
        self.show_soon(cx);
    }

    pub(crate) fn forget_parts(&mut self, keys: &[String], cx: &mut Context<Self>) {
        if !keys.is_empty() {
            self.attached.forget(keys);
            self.show_soon(cx);
        }
    }
}

#[cfg(test)]
mod tests {
    use paseo_workspaces::HostId;

    use super::*;

    fn part(key: &str, text: &str) -> Part {
        Part {
            key: key.into(),
            title: String::new(),
            label: String::new(),
            text: text.into(),
        }
    }

    #[test]
    fn a_part_is_there_once_and_leaves_all_workspaces() {
        let [one, two] = ["1", "2"].map(|id| WorkspaceKey {
            host: HostId("host".into()),
            id: id.into(),
        });
        let mut all = Attached::default();
        for (workspace, part) in [
            (&one, part("a", "old")),
            (&one, part("b", "")),
            (&one, part("a", "new")),
            (&two, part("a", "old")),
        ] {
            all.add(workspace, &part);
        }
        assert_eq!(*all.0[&one], [part("b", ""), part("a", "new")]);
        all.forget(&["a".into()]);
        assert_eq!(*all.0[&one], [part("b", "")]);
        assert!(all.0[&two].is_empty());
    }
}
