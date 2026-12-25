use std::collections::{HashMap, HashSet};
use std::sync::{Mutex, MutexGuard, PoisonError};

use paseo_core::agents::Standing;

/// The standing of each workspace that a client saw last, and since when it is so.
///
/// An agent only knows when it changed last. A new name changes it too, but the workspace of the
/// agent stands as it did before.
#[derive(Debug, Default)]
pub struct Standings(Mutex<HashMap<String, (Standing, String)>>);

impl Standings {
    fn known(&self) -> MutexGuard<'_, HashMap<String, (Standing, String)>> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Since when a workspace stands so. `first` counts if the client did not see it before.
    pub(super) fn since(
        &self,
        workspace: &str,
        standing: Standing,
        first: Option<String>,
        now: impl FnOnce() -> String,
    ) -> Option<String> {
        let mut known = self.known();
        let since = match known.get(workspace) {
            Some((before, since)) if *before == standing => return Some(since.clone()),
            Some(_) => now(),
            None => first?,
        };
        known.insert(workspace.to_owned(), (standing, since.clone()));
        Some(since)
    }

    /// Forgets a workspace that is archived or gone.
    pub fn forget(&self, workspace: &str) {
        self.known().remove(workspace);
    }

    pub fn keep_only(&self, active: &HashSet<String>) {
        self.known()
            .retain(|workspace, _| active.contains(workspace));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_another_standing_starts_anew() {
        let standings = Standings::default();
        let look = |standing, first: Option<&str>| {
            let first = first.map(str::to_owned);
            standings.since("w", standing, first, || "now".into())
        };
        assert_eq!(look(Standing::Done, None), None);
        assert_eq!(look(Standing::Done, Some("1")).as_deref(), Some("1"));
        assert_eq!(look(Standing::Done, Some("2")).as_deref(), Some("1"));
        assert_eq!(look(Standing::Running, Some("3")).as_deref(), Some("now"));
        standings.keep_only(&HashSet::from(["w".into()]));
        assert_eq!(look(Standing::Running, Some("4")).as_deref(), Some("now"));
        standings.forget("w");
        assert_eq!(look(Standing::Running, Some("5")).as_deref(), Some("5"));
    }
}
