//! What a path leads to that stands in code or in a terminal, where nobody wrote it as a link.

use super::file::{Context, FileTarget, Link, classify, is_absolute};

/// What is known without asking the daemon.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Known {
    Nowhere,
    File(FileTarget),
    /// The daemon has to look for a file of the workspace whose path ends with `ending`.
    LookFor {
        ending: String,
        target: FileTarget,
    },
}

impl Known {
    pub fn of(text: &str, workspace: Option<&str>) -> Self {
        let context = Context {
            workspace,
            ..Context::default()
        };
        let root = workspace.map(clean).filter(|root| !root.is_empty());
        let (target, is_sure) = match classify(text, context) {
            None | Some(Link::External) => return Self::Nowhere,
            Some(Link::File(target)) => (target, true),
            Some(Link::MaybeFile(target)) => (target, false),
        };
        let path = target.path.replace('\\', "/");
        let word = text.trim();
        let is_exact = is_absolute(word) || word.to_lowercase().starts_with("file://");
        let inside = root.as_deref().and_then(|root| {
            let inside = path.strip_prefix(root.trim_end_matches('/'))?;
            inside.strip_prefix('/')
        });
        if is_sure && (is_exact || inside.is_none()) {
            return Self::File(target);
        }
        if root.is_none() {
            return Self::Nowhere;
        }
        let name = || path.rsplit('/').next().unwrap_or_default();
        Self::LookFor {
            ending: inside.unwrap_or_else(name).to_owned(),
            target,
        }
    }
}

fn clean(folder: &str) -> String {
    folder.trim().replace('\\', "/")
}

/// The whole path of a file that the daemon found in the workspace.
pub fn in_workspace(workspace: &str, found: &str) -> String {
    let workspace = clean(workspace);
    let found = found.replace('\\', "/");
    let workspace = workspace.trim_end_matches('/');
    format!("{workspace}/{}", found.trim_start_matches('/'))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_an_exact_path_needs_no_search() {
        let known = |text| match Known::of(text, Some("/work/")) {
            Known::Nowhere => "nowhere".into(),
            Known::File(target) => target.path,
            Known::LookFor { ending, .. } => format!("*{ending}"),
        };
        for (text, expected) in [
            ("src/main.rs:12", "*src/main.rs"),
            ("main.rs:12", "*main.rs"),
            ("/work/src/main.rs", "/work/src/main.rs"),
            ("/etc/hosts", "/etc/hosts"),
            ("file:///etc/hosts", "/etc/hosts"),
            ("~/notes.md", "~/notes.md"),
            ("https://paseo.sh/a.md", "nowhere"),
            ("and/or", "nowhere"),
        ] {
            assert_eq!(known(text), expected, "{text}");
        }
        assert_eq!(in_workspace("/work/", "a/b.rs"), "/work/a/b.rs");
    }
}
