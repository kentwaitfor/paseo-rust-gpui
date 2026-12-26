//! Where the links to files in a text lead, and what the daemon has to be asked for that.

use super::file::{Context, FileTarget, Link, classify, is_absolute, looks_like_file};
use crate::characters::is_space;

/// Who made it a link.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Origin {
    /// Somebody wrote it as a link.
    Written,
    /// It was found in a text.
    Text,
    /// It was found in code, or in a terminal.
    Code,
}

/// What is known of a link without asking the daemon.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Lead {
    Nowhere,
    /// Not for Paseo to open.
    Outside,
    File(FileTarget),
    LookFor(Search),
}

/// The daemon has to look for a file of the workspace.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Search {
    /// The path of the file ends with this.
    pub ending: String,
    /// What was written. Its path is only a guess.
    pub target: FileTarget,
}

impl Lead {
    /// `folder` is that of the document with the link, if it is one.
    pub fn of(text: &str, origin: Origin, workspace: Option<&str>, folder: Option<&str>) -> Self {
        let context = Context {
            workspace,
            folder,
            is_written_link: origin == Origin::Written,
            is_address: match origin {
                Origin::Written => true,
                Origin::Text => !looks_like_file(text),
                Origin::Code => false,
            },
        };
        let (target, is_sure) = match classify(text, context) {
            None => return Self::Nowhere,
            Some(Link::External) => return Self::Outside,
            Some(Link::File(target)) => (target, true),
            Some(Link::MaybeFile(target)) => (target, false),
        };
        let inside = after_workspace(&target.path, workspace);
        if is_sure && (origin != Origin::Code || is_exact(text.trim()) || inside.is_none()) {
            return Self::File(target);
        }
        if workspace.and_then(clean).is_none() {
            return Self::Nowhere;
        }
        let path = target.path.replace('\\', "/");
        let name = || path.rsplit('/').next().unwrap_or_default().to_owned();
        Self::LookFor(Search {
            ending: inside.unwrap_or_else(name),
            target,
        })
    }
}

impl Search {
    /// Agents that work in a folder of folders often leave the first of them out. This looks for such a file.
    pub fn moved(target: &FileTarget, workspace: Option<&str>) -> Option<Self> {
        let raw = &target.raw;
        if is_exact(raw) || raw.starts_with("~/") || raw.ends_with('/') {
            return None;
        }
        let ending = after_workspace(&target.path, workspace)?;
        let is_file = ending.contains('/') && looks_like_file(&ending.replace(is_space, "%20"));
        is_file.then(|| Self {
            ending,
            target: target.clone(),
        })
    }

    /// The daemon found the file at this path of the workspace.
    pub fn found(&self, workspace: &str, path: &str) -> FileTarget {
        FileTarget {
            path: in_workspace(workspace, path),
            ..self.target.clone()
        }
    }
}

fn is_exact(text: &str) -> bool {
    is_absolute(text) || text.to_lowercase().starts_with("file://")
}

fn clean(folder: &str) -> Option<String> {
    let folder = folder.trim().replace('\\', "/");
    (!folder.is_empty()).then_some(folder)
}

fn after_workspace(path: &str, workspace: Option<&str>) -> Option<String> {
    let workspace = clean(workspace?)?;
    let path = path.replace('\\', "/");
    let inside = path.strip_prefix(workspace.trim_end_matches('/'))?;
    inside.strip_prefix('/').map(str::to_owned)
}

/// The whole path of a file that the daemon found in the workspace.
fn in_workspace(workspace: &str, found: &str) -> String {
    let workspace = workspace.trim().replace('\\', "/");
    let found = found.replace('\\', "/");
    let workspace = workspace.trim_end_matches('/');
    format!("{workspace}/{}", found.trim_start_matches('/'))
}

#[cfg(test)]
mod tests {
    use super::super::Lines;
    use super::*;

    fn led(text: &str, origin: Origin, workspace: Option<&str>) -> String {
        match Lead::of(text, origin, workspace, None) {
            Lead::Nowhere => "nowhere".into(),
            Lead::Outside => "outside".into(),
            Lead::File(target) => target.path,
            Lead::LookFor(Search { ending, target }) => {
                assert_eq!(target.raw, text);
                format!("*{ending}")
            }
        }
    }

    #[test]
    fn only_an_exact_path_in_code_needs_no_search() {
        for (text, expected) in [
            ("src/main.rs:12", "*src/main.rs"),
            ("main.rs:12", "*main.rs"),
            ("docs/my%20file.md", "*docs/my%20file.md"),
            ("/work/src/main.rs", "/work/src/main.rs"),
            ("/etc/hosts", "/etc/hosts"),
            ("file:///etc/hosts", "/etc/hosts"),
            ("~/notes.md", "~/notes.md"),
            ("https://paseo.sh/a.md", "outside"),
            ("and/or", "nowhere"),
            ("my file.md", "nowhere"),
        ] {
            assert_eq!(led(text, Origin::Code, Some("/work/")), expected, "{text}");
        }
        assert_eq!(led("main.rs", Origin::Code, None), "nowhere");
    }

    #[test]
    fn a_written_link_is_taken_at_its_word() {
        for (text, origin, expected) in [
            ("missing.png", Origin::Written, "/work/missing.png"),
            ("docs/guides", Origin::Written, "/work/docs/guides"),
            (
                "docs/my%20file.md",
                Origin::Written,
                "/work/docs/my file.md",
            ),
            ("docs/guides", Origin::Text, "nowhere"),
            ("src/main.rs", Origin::Text, "/work/src/main.rs"),
            ("docs/my%20file.md", Origin::Text, "/work/docs/my%20file.md"),
            ("main.rs", Origin::Text, "*main.rs"),
        ] {
            assert_eq!(led(text, origin, Some("/work")), expected, "{text}");
        }
        let folder = Some("/work/docs");
        let Lead::File(target) =
            Lead::of("../README.md#L3", Origin::Written, Some("/work"), folder)
        else {
            panic!("a file");
        };
        assert_eq!(target.path, "/work/README.md");
        assert_eq!(target.lines.start, Some(3));
    }

    /// The cases of Paseo's own tests.
    #[test]
    fn a_file_in_a_folder_can_be_in_another_folder() {
        let search = |raw: &str, path: &str, workspace| {
            let target = FileTarget {
                raw: raw.into(),
                path: path.into(),
                lines: Lines::default(),
            };
            Some(Search::moved(&target, Some(workspace))?.ending)
        };
        let raw = "schema/x.md:12-14";
        let found = search(raw, "/work/schema/x.md", "/work");
        assert_eq!(found.as_deref(), Some("schema/x.md"));
        let found = search("a%20b/x.md", "/work/a b/x.md", "/work");
        assert_eq!(found.as_deref(), Some("a b/x.md"));
        for (raw, path, workspace) in [
            (raw, "/work/file.ts", "/work"),
            (raw, "/tmp/schema/x.md", "/work"),
            (raw, "~/schema/x.md", "/work"),
            (raw, "/work/schema/x.md", "  "),
            ("/work/schema/x.md", "/work/schema/x.md", "/work"),
            ("file:///work/schema/x.md", "/work/schema/x.md", "/work"),
            ("C:/repo/schema/x.md", "C:/repo/schema/x.md", "C:/repo"),
            ("docs/guides", "/work/docs/guides", "/work"),
            ("docs/guides/", "/work/docs/guides", "/work"),
        ] {
            assert_eq!(search(raw, path, workspace), None, "{raw} {path}");
        }
    }

    #[test]
    fn what_was_found_keeps_its_lines() {
        let Lead::LookFor(search) = Lead::of("b.rs:7", Origin::Code, Some("/work/"), None) else {
            panic!("a search");
        };
        let target = search.found("/work/", "a/b.rs");
        assert_eq!(
            (&*target.path, target.lines.start),
            ("/work/a/b.rs", Some(7))
        );
    }
}
