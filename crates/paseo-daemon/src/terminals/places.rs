//! Which workspace a terminal belongs to.

use std::collections::BTreeSet;

use paseo_core::suggestions::resolved;

/// The folders of all active workspaces.
#[derive(Debug, Default)]
pub struct Places(Vec<Place>);

#[derive(Debug)]
pub struct Place {
    pub workspace: String,
    pub folder: String,
}

impl Places {
    pub fn new(places: Vec<Place>) -> Self {
        Self(places)
    }

    /// Every folder once.
    pub fn folders(&self) -> BTreeSet<String> {
        self.0.iter().map(|place| place.folder.clone()).collect()
    }

    /// The workspaces in exactly this folder.
    pub fn in_folder(&self, folder: &str) -> impl Iterator<Item = &str> {
        let here = self.0.iter().filter(move |place| place.folder == folder);
        here.map(|place| place.workspace.as_str())
    }

    pub fn has(&self, workspace: &str) -> bool {
        self.0.iter().any(|place| place.workspace == workspace)
    }

    /// Whether a list for `folder` has a terminal in `cwd`. The terminal belongs to the innermost
    /// workspace around it, and only that one lists it.
    pub fn lists(&self, folder: &str, cwd: &str) -> bool {
        match self.around(cwd) {
            Some(place) => is_same(folder, &place.folder),
            None => self.0.is_empty() || is_within(folder, cwd),
        }
    }

    /// The workspace for a client that only names a folder.
    pub fn workspace_of(&self, cwd: &str) -> Option<&str> {
        let exact = || self.0.iter().find(|place| is_same(&place.folder, cwd));
        let place = exact().or_else(|| self.around(cwd));
        place.map(|place| place.workspace.as_str())
    }

    /// The first one, if several have the same folder.
    fn around(&self, cwd: &str) -> Option<&Place> {
        let mut found: Option<&Place> = None;
        for place in self.0.iter().filter(|one| is_within(&one.folder, cwd)) {
            if found.is_none_or(|found| place.folder.len() > found.folder.len()) {
                found = Some(place);
            }
        }
        found
    }
}

/// As in Paseo, nothing is within `/` but itself.
pub fn is_within(folder: &str, path: &str) -> bool {
    let (folder, path) = (resolved("/", folder), resolved("/", path));
    path == folder || path.starts_with(&format!("{folder}/"))
}

fn is_same(one: &str, other: &str) -> bool {
    resolved("/", one) == resolved("/", other)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn places(places: &[(&str, &str)]) -> Places {
        let place = |&(workspace, folder): &(&str, &str)| Place {
            workspace: workspace.into(),
            folder: folder.into(),
        };
        Places::new(places.iter().map(place).collect())
    }

    #[test]
    fn a_terminal_belongs_to_the_innermost_workspace() {
        let places = places(&[("outer", "/w"), ("inner", "/w/a/b"), ("twin", "/w/a/b")]);
        for (folder, cwd, expected) in [
            ("/w", "/w", true),
            ("/w/", "/w/a", true),
            ("/w", "/w/a/b/c", false),
            ("/w/a/b", "/w/a/b/c", true),
            ("/w/a", "/w/a", false),
            ("/w", "/we", false),
            // No workspace is around these.
            ("/x", "/x/y", true),
            ("/", "/x", false),
        ] {
            assert_eq!(places.lists(folder, cwd), expected, "{folder} {cwd}");
        }
        assert!(Places::default().lists("/", "/x"));
        for (cwd, workspace) in [
            ("/w/a/b/", Some("inner")),
            ("/w/a/b/c", Some("inner")),
            ("/w/a", Some("outer")),
            ("/x", None),
        ] {
            assert_eq!(places.workspace_of(cwd), workspace, "{cwd}");
        }
    }
}
