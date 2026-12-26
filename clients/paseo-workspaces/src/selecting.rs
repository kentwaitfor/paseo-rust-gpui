//! Several workspaces that the user picks out, to do something with all of them.

use crate::key::WorkspaceKey;

/// It is there while the user picks, also when nothing is left in it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Selection {
    /// In the order in which they were picked.
    picked: Vec<WorkspaceKey>,
    /// Where a range starts: at the one that the user picked or put back last.
    anchor: Option<WorkspaceKey>,
    /// What was picked before the first range from the anchor. The next one starts from it again, so
    /// a range can also become shorter.
    before_range: Option<Vec<WorkspaceKey>>,
}

impl Selection {
    pub fn new(first: WorkspaceKey) -> Self {
        Self {
            picked: vec![first.clone()],
            anchor: Some(first),
            before_range: None,
        }
    }

    pub fn picked(&self) -> &[WorkspaceKey] {
        &self.picked
    }

    pub fn has(&self, key: &WorkspaceKey) -> bool {
        self.picked.contains(key)
    }

    /// Picks it, or puts it back.
    pub fn toggle(&mut self, key: &WorkspaceKey) {
        if self.has(key) {
            self.picked.retain(|own| own != key);
        } else {
            self.picked.push(key.clone());
        }
        self.start_from(key);
    }

    /// Picks everything from the anchor to this one. `visible` are those that are to see, from top to
    /// bottom.
    pub fn extend_to(&mut self, key: &WorkspaceKey, visible: &[WorkspaceKey]) {
        let place = |key| visible.iter().position(|own| own == key);
        let ends = self.anchor.as_ref().and_then(place).zip(place(key));
        let Some((anchor, end)) = ends else {
            add(&mut self.picked, key);
            self.start_from(key);
            return;
        };
        let before = self.before_range.get_or_insert_with(|| self.picked.clone());
        self.picked.clone_from(before);
        for own in &visible[anchor.min(end)..=anchor.max(end)] {
            add(&mut self.picked, own);
        }
    }

    /// Forgets those that are gone.
    pub fn keep(&mut self, is_there: impl Fn(&WorkspaceKey) -> bool) {
        self.picked.retain(&is_there);
        self.anchor.take_if(|own| !is_there(own));
        if let Some(before) = &mut self.before_range {
            before.retain(&is_there);
        }
    }

    fn start_from(&mut self, key: &WorkspaceKey) {
        self.anchor = Some(key.clone());
        self.before_range = None;
    }
}

fn add(picked: &mut Vec<WorkspaceKey>, key: &WorkspaceKey) {
    if !picked.contains(key) {
        picked.push(key.clone());
    }
}
