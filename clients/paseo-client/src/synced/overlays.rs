//! What the user did and the daemon has not confirmed yet, shown on top of what it did say.

use std::collections::BTreeSet;
use std::sync::Arc;

use super::{Collection, Resource};

type Change<R> = Box<dyn Fn(Option<Collection<R>>) -> Option<Collection<R>> + Send>;
type Test<R> = Box<dyn Fn(&Collection<R>) -> bool + Send>;

pub struct Overlay<R: Resource> {
    apply: Change<R>,
    /// What is pending, for the interface.
    key: Option<String>,
    settled: Option<Test<R>>,
}

impl<R: Resource> Overlay<R> {
    /// Takes and returns `None` for a list that has not come yet.
    pub fn new(
        apply: impl Fn(Option<Collection<R>>) -> Option<Collection<R>> + Send + 'static,
    ) -> Self {
        Self {
            apply: Box::new(apply),
            key: None,
            settled: None,
        }
    }

    #[must_use]
    pub fn key(mut self, key: impl Into<String>) -> Self {
        self.key = Some(key.into());
        self
    }

    /// Tells whether the daemon's own list shows the change. Without it, the overlay goes as soon
    /// as the daemon agreed.
    #[must_use]
    pub fn settled(mut self, settled: impl Fn(&Collection<R>) -> bool + Send + 'static) -> Self {
        self.settled = Some(Box::new(settled));
        self
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct OverlayId(pub(super) u64);

struct Active<R: Resource> {
    id: OverlayId,
    overlay: Overlay<R>,
    /// The last request to the daemon when it agreed. The answer to any later one knows of it.
    agreed_at: Option<u64>,
}

pub(super) struct Overlays<R: Resource> {
    active: Vec<Active<R>>,
}

impl<R: Resource> Default for Overlays<R> {
    fn default() -> Self {
        Self { active: vec![] }
    }
}

impl<R: Resource> Overlays<R> {
    pub fn add(&mut self, id: OverlayId, overlay: Overlay<R>) {
        self.active.push(Active {
            id,
            overlay,
            agreed_at: None,
        });
    }

    pub fn remove(&mut self, id: OverlayId) {
        self.active.retain(|one| one.id != id);
    }

    /// The daemon agreed. `None` if that is known already or the overlay is gone, and otherwise
    /// whether the list shows the change, as far as anybody can tell.
    pub fn agree(
        &mut self,
        id: OverlayId,
        requests: u64,
        list: Option<&Collection<R>>,
    ) -> Option<bool> {
        let mut active = self.active.iter_mut();
        let one = active.find(|one| one.id == id && one.agreed_at.is_none())?;
        one.agreed_at = Some(requests);
        Some(match (&one.overlay.settled, list) {
            (None, _) => true,
            (Some(settled), Some(list)) => settled(list),
            (Some(_), None) => false,
        })
    }

    /// Drops what the daemon agreed to and its list now shows, or never will.
    pub fn prune(&mut self, list: &Collection<R>, answered: Option<u64>) {
        self.active.retain(|one| {
            let Some(agreed_at) = one.agreed_at else {
                return true;
            };
            let is_settled = one.overlay.settled.as_ref().is_none_or(|test| test(list));
            !is_settled && answered.is_none_or(|request| request <= agreed_at)
        });
    }

    pub fn drop_agreed(&mut self) {
        self.active.retain(|one| one.agreed_at.is_none());
    }

    /// Whether the daemon agreed to something after it was asked for this answer.
    pub fn outrun(&self, answered: u64) -> bool {
        let mut agreed = self.active.iter().filter_map(|one| one.agreed_at);
        agreed.any(|at| at >= answered)
    }

    pub fn show(&self, list: Option<&Arc<Collection<R>>>) -> Option<Arc<Collection<R>>> {
        if self.active.is_empty() {
            return list.cloned();
        }
        let list = list.map(|list| Collection::clone(list));
        let shown = self
            .active
            .iter()
            .fold(list, |shown, one| (one.overlay.apply)(shown));
        shown.map(Arc::new)
    }

    pub fn is_empty(&self) -> bool {
        self.active.is_empty()
    }

    pub fn pending(&self) -> BTreeSet<String> {
        let keys = self.active.iter().filter_map(|one| one.overlay.key.clone());
        keys.collect()
    }
}
