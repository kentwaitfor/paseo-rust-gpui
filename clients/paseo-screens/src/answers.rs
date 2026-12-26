//! What the daemon said to one kind of question about a folder, by what the user looked for.

use std::collections::{BTreeMap, BTreeSet};
use std::time::Duration;

use paseo_workspaces::FolderKey;
use web_time::Instant;

/// So long an answer needs no new one.
const FRESH: Duration = Duration::from_secs(15);

pub(crate) struct Answers<T> {
    folder: Option<FolderKey>,
    known: BTreeMap<String, (Instant, T)>,
    running: BTreeSet<String>,
    /// What is looked for now. `None` while nobody looks.
    wanted: Option<String>,
    /// What was looked for before that, and answered. It is to see until there is something newer.
    before: Option<String>,
}

impl<T> Default for Answers<T> {
    fn default() -> Self {
        Self {
            folder: None,
            known: BTreeMap::new(),
            running: BTreeSet::new(),
            wanted: None,
            before: None,
        }
    }
}

impl<T> Answers<T> {
    /// True if the daemon has to be asked, whose answer goes to [`Self::answered`]. Nothing that was
    /// said of one folder is about another.
    pub(crate) fn want(&mut self, folder: &FolderKey, text: &str, now: Instant) -> bool {
        if self.folder.as_ref() != Some(folder) {
            *self = Self {
                folder: Some(folder.clone()),
                ..Self::default()
            };
        }
        if self.wanted.as_deref() == Some(text) {
            return false;
        }
        self.leave();
        self.wanted = Some(text.into());
        let known = self.known.get(text);
        let is_fresh = known.is_some_and(|(at, _)| now.duration_since(*at) < FRESH);
        !is_fresh && self.running.insert(text.into())
    }

    /// Nobody looks for something any more. Whoever comes back may get another answer.
    pub(crate) fn leave(&mut self) {
        let left = self.wanted.take();
        self.before = left
            .filter(|text| self.known.contains_key(text))
            .or(self.before.take());
    }

    /// `None` if it failed. It is asked again only when the user looks for something else.
    pub(crate) fn answered(
        &mut self,
        folder: &FolderKey,
        text: &str,
        said: Option<T>,
        now: Instant,
    ) {
        if self.folder.as_ref() != Some(folder) {
            return;
        }
        self.running.remove(text);
        if let Some(said) = said {
            self.known.insert(text.into(), (now, said));
        }
    }

    pub(crate) fn is_running(&self) -> bool {
        let wanted = self.wanted.as_ref();
        wanted.is_some_and(|text| self.running.contains(text))
    }

    pub(crate) fn shown(&self) -> Option<&T> {
        let of = |text: &Option<String>| self.known.get(text.as_ref()?);
        let known = of(&self.wanted).or_else(|| of(&self.before));
        known.map(|(_, said)| said)
    }
}

#[cfg(test)]
mod tests {
    use paseo_workspaces::{Folder, HostId};

    use super::*;

    fn folder(path: &str) -> FolderKey {
        FolderKey::new(HostId("host".into()), Folder::new(path))
    }

    #[test]
    fn an_answer_stays_until_there_is_a_newer_one() {
        let start = Instant::now();
        let mut all = Answers::default();
        assert!(all.want(&folder("/a"), "", start));
        assert!(!all.want(&folder("/a"), "", start));
        assert!(all.is_running());
        all.answered(&folder("/a"), "", Some(1), start);
        assert_eq!((all.shown(), all.is_running()), (Some(&1), false));
        assert!(all.want(&folder("/a"), "x", start));
        assert_eq!((all.shown(), all.is_running()), (Some(&1), true));
        all.answered(&folder("/a"), "x", None, start);
        assert_eq!((all.shown(), all.is_running()), (Some(&1), false));
        assert!(!all.want(&folder("/a"), "x", start));
        // It failed, so there is nothing to go back to but what was there before.
        all.leave();
        assert_eq!(all.shown(), Some(&1));
        assert!(all.want(&folder("/a"), "x", start));
        all.answered(&folder("/a"), "x", Some(2), start);
        assert_eq!(all.shown(), Some(&2));
    }

    #[test]
    fn it_asks_again_after_a_while_and_for_another_folder() {
        let start = Instant::now();
        let mut all = Answers::default();
        all.want(&folder("/a"), "", start);
        all.answered(&folder("/a"), "", Some(1), start);
        all.leave();
        assert!(!all.want(&folder("/a"), "", start + FRESH / 2));
        all.leave();
        assert!(all.want(&folder("/a"), "", start + FRESH));
        assert!(all.want(&folder("/b"), "", start));
        // This one comes too late.
        all.answered(&folder("/a"), "", Some(3), start);
        assert_eq!((all.shown(), all.is_running()), (None, true));
    }
}
