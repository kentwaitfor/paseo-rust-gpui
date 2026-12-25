//! Where a changed file is. Git tells every path from the root of its repository, and a workspace can
//! be a folder deeper in it.

use paseo_client::checkouts::CheckoutStatus;

/// The repository around a workspace.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Place {
    root: String,
    /// The workspace from the root on, which is empty if it is the root. None if nobody can tell.
    workspace: Option<String>,
}

impl Place {
    pub fn of(status: &CheckoutStatus) -> Self {
        let folder = status.folder.trim();
        let git = status.git.as_ref();
        let root = git
            .map(|git| git.root.trim())
            .filter(|root| !root.is_empty());
        let workspace = match (git.map(|git| &git.path_in_root), root) {
            (Some(Some(told)), _) => told.as_deref().and_then(normal),
            // Daemons up to 0.21.1 do not tell. A link in one of the paths can hide where it is.
            (_, Some(root)) => Some(inside(&slashes(folder), &slashes(root)).unwrap_or_default()),
            (_, None) => Some(String::new()),
        };
        Self {
            root: root.unwrap_or(folder).to_owned(),
            workspace,
        }
    }

    pub fn root(&self) -> &str {
        &self.root
    }

    /// The path in the workspace, if it is in there.
    pub fn in_workspace(&self, changed: &str) -> Option<String> {
        let changed = normal(changed)?;
        let own = match self.workspace.as_deref()? {
            "" => changed,
            workspace => {
                let same = |one: &str| match is_windows(&slashes(&self.root)) {
                    true => one.eq_ignore_ascii_case(workspace),
                    false => one == workspace,
                };
                let (folder, rest) = changed.split_at_checked(workspace.len())?;
                rest.strip_prefix('/').filter(|_| same(folder))?.to_owned()
            }
        };
        (!own.is_empty()).then_some(own)
    }

    /// On the machine of the daemon.
    pub fn full(&self, changed: &str) -> String {
        let changed = normal(changed).unwrap_or_default();
        format!("{}/{changed}", self.root.trim_end_matches(['/', '\\']))
    }

    /// What its tab is called by: the path in the workspace, or the whole one if it is elsewhere.
    pub fn target(&self, changed: &str) -> String {
        self.in_workspace(changed)
            .unwrap_or_else(|| self.full(changed))
    }
}

fn slashes(path: &str) -> String {
    path.replace('\\', "/")
}

fn is_windows(path: &str) -> bool {
    let bytes = path.as_bytes();
    matches!(bytes, [drive, b':', b'/', ..] if drive.is_ascii_alphabetic())
}

/// None if it leads out of where it starts.
fn normal(path: &str) -> Option<String> {
    let path = slashes(path.trim());
    let mut parts = vec![];
    for part in path.split('/') {
        match part {
            "" | "." => {}
            ".." => {
                parts.pop()?;
            }
            part => parts.push(part),
        }
    }
    Some(parts.join("/"))
}

/// What is left of a path behind a folder.
fn inside(path: &str, folder: &str) -> Option<String> {
    let folder = folder.trim_end_matches('/');
    let (start, rest) = path.split_at_checked(folder.len())?;
    let is_same = match is_windows(path) {
        true => start.eq_ignore_ascii_case(folder),
        false => start == folder,
    };
    normal(rest.strip_prefix('/').filter(|_| is_same)?)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn place(root: &str, workspace: Option<&str>) -> Place {
        Place {
            root: root.into(),
            workspace: workspace.map(Into::into),
        }
    }

    #[test]
    fn a_file_of_a_whole_repository_has_the_same_path_everywhere() {
        let place = place("/code/app", Some(""));
        assert_eq!(place.in_workspace("src/a.rs").as_deref(), Some("src/a.rs"));
        assert_eq!(place.target("src/a.rs"), "src/a.rs");
        assert_eq!(place.full("src/a.rs"), "/code/app/src/a.rs");
    }

    #[test]
    fn a_workspace_deeper_in_a_repository_has_only_some_of_its_files() {
        let place = place("/code", Some("apps/web"));
        assert_eq!(place.target("apps/web/a.ts"), "a.ts");
        // It only begins with the same letters.
        assert_eq!(place.in_workspace("apps/website/a.ts"), None);
        assert_eq!(place.target("README.md"), "/code/README.md");
    }

    #[test]
    fn windows_does_not_care_about_the_case_of_letters() {
        let own = place(r"C:\code", Some("Apps"));
        assert_eq!(own.in_workspace("apps/a.ts").as_deref(), Some("a.ts"));
        assert_eq!(place("/code", Some("Apps")).in_workspace("apps/a.ts"), None);
    }

    #[test]
    fn a_workspace_that_nobody_can_place_has_no_file() {
        let place = place("/code", None);
        assert_eq!(place.target("a.ts"), "/code/a.ts");
    }

    #[test]
    fn older_daemons_leave_it_to_the_paths() {
        assert_eq!(
            inside("/code/apps/web", "/code").as_deref(),
            Some("apps/web")
        );
        assert_eq!(inside("/code", "/code"), None);
        assert_eq!(inside("/link/web", "/code"), None);
        assert_eq!(inside("C:/Code/web", "c:/code").as_deref(), Some("web"));
    }
}
