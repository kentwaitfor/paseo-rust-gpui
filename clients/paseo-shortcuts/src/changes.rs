//! What a person changed about the shortcuts.

use std::collections::BTreeMap;

use crate::table::Id;

/// Where Paseo keeps them.
pub const CHANGES: &str = "@paseo:keyboard-shortcut-overrides";

/// The keys that a person chose, or none, for each shortcut that is not as it came.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Changes(BTreeMap<String, Option<String>>);

impl Changes {
    /// Whatever can't be read counts as no changes.
    pub fn read(kept: &str) -> Self {
        Self(serde_json::from_str(kept).unwrap_or_default())
    }

    /// As it is kept.
    pub fn written(&self) -> String {
        serde_json::to_string(&self.0).expect("names and keys are text")
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// Whether there is anything to put back.
    pub fn has(&self, id: Id) -> bool {
        self.0.contains_key(id.as_str())
    }

    pub fn choose(&mut self, id: Id, keys: &str) {
        self.0.insert(id.as_str().to_owned(), Some(keys.to_owned()));
    }

    /// The shortcut has no keys any more.
    pub fn take_away(&mut self, id: Id) {
        self.0.insert(id.as_str().to_owned(), None);
    }

    /// The shortcut has the keys that it came with.
    pub fn put_back(&mut self, id: Id) {
        self.0.remove(id.as_str());
    }

    pub(crate) fn of(&self, id: Id) -> Change<'_> {
        match self.0.get(id.as_str()).map(Option::as_deref) {
            None => Change::None,
            Some(None | Some("")) => Change::Away,
            Some(Some(keys)) => Change::Keys(keys),
        }
    }
}

pub(crate) enum Change<'a> {
    None,
    Away,
    Keys(&'a str),
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn changes_are_kept_as_in_paseo() {
        let mut changes = Changes::default();
        changes.choose(Id("one"), "Ctrl+K");
        changes.take_away(Id("two"));
        changes.choose(Id("three"), "Alt+K");
        changes.put_back(Id("three"));
        assert_eq!(changes.written(), r#"{"one":"Ctrl+K","two":null}"#);
        assert_eq!(Changes::read(&changes.written()), changes);
    }

    #[test]
    fn what_is_broken_counts_as_no_changes() {
        for kept in ["", "[]", r#"{"one":1,"two":"Ctrl+K"}"#] {
            assert!(Changes::read(kept).is_empty(), "{kept}");
        }
    }
}
