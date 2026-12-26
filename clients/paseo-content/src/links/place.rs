//! Where a file is, by the path that somebody has of it and the folder of a workspace.

use super::file::{FileTarget, clean_folder, is_absolute, is_in_home, starts_with_drive};
use super::picture::{absolute, without_dots};
use crate::characters::trim;

/// What an agent wrote the path of. It is relative if it is in the workspace.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Mentioned {
    /// It can still be a folder. Only the daemon knows.
    File(String),
    Folder(String),
}

pub fn mentioned(path: &str, workspace: Option<&str>) -> Option<Mentioned> {
    let path = clean_folder(path)?;
    let within = workspace
        .and_then(clean_folder)
        .and_then(|workspace| after(&path, &workspace));
    let path = within.unwrap_or(&path);
    let path = path.strip_prefix("./").unwrap_or(path);
    if path.is_empty() || path == "." {
        return Some(Mentioned::Folder(".".to_owned()));
    }
    let folder = path.trim_end_matches('/');
    Some(match (folder.len() < path.len(), folder) {
        (false, _) => Mentioned::File(path.to_owned()),
        (true, "") => Mentioned::Folder(".".to_owned()),
        (true, folder) => Mentioned::Folder(folder.to_owned()),
    })
}

/// The path from a folder that both paths tell in full. Windows does not care for the case of letters.
fn after<'a>(path: &'a str, folder: &str) -> Option<&'a str> {
    if !is_absolute(path) || !is_absolute(folder) {
        return None;
    }
    let folder = folder.trim_end_matches('/');
    let start = path.get(..folder.len())?;
    let is_same = if starts_with_drive(path) {
        start.to_lowercase() == folder.to_lowercase()
    } else {
        start == folder
    };
    let rest = &path[folder.len()..];
    (is_same && (rest.is_empty() || rest.starts_with('/'))).then(|| rest.get(1..).unwrap_or(""))
}

/// The path that other programs on the same computer know. One in the home folder stays as it is.
pub fn full_path(path: &str, workspace: &str) -> String {
    let workspace = trim(workspace);
    if is_in_home(path) || is_absolute(path) || workspace.is_empty() {
        return path.to_owned();
    }
    let is_slash = |c| matches!(c, '/' | '\\');
    let start = workspace.trim_end_matches(is_slash);
    // A whole disk keeps its slash.
    let folder = if is_absolute(workspace) && !is_absolute(start) {
        &workspace[..=start.len()]
    } else {
        start
    };
    let parts: Vec<_> = path
        .split(is_slash)
        .filter(|part| !part.is_empty())
        .collect();
    if parts.is_empty() || path == "." {
        return folder.to_owned();
    }
    let slash = if folder.contains('\\') { "\\" } else { "/" };
    format!("{start}{slash}{}", parts.join(slash))
}

/// The path from the folder of the workspace, if the file is in it.
pub fn relative_path(path: &str, workspace: &str) -> Option<String> {
    if is_in_home(workspace) || is_in_home(path) {
        return None;
    }
    let workspace = absolute(trim(workspace))?;
    let path = path.replace('\\', "/");
    let path = if is_absolute(&path) {
        after(&absolute(&path)?, &workspace)?.to_owned()
    } else {
        let mut depth = 0;
        for part in path.split('/') {
            match part {
                "" | "." => {}
                ".." if depth == 0 => return None,
                ".." => depth -= 1,
                _ => depth += 1,
            }
        }
        without_dots(&path)
    };
    (!path.is_empty()).then_some(path)
}

/// Whether both full paths lead to the same folder.
pub fn is_same_folder(path: &str, folder: &str) -> bool {
    let both = absolute(trim(path)).zip(absolute(trim(folder)));
    both.is_some_and(|(path, folder)| after(&path, &folder) == Some(""))
}

/// What a link to a file says about where it leads.
pub fn shown_path(target: &FileTarget, workspace: Option<&str>) -> String {
    let path = &target.path;
    let mut shown = match workspace {
        Some(workspace) if is_same_folder(path, workspace) => ".".to_owned(),
        Some(workspace) => relative_path(path, workspace).unwrap_or_else(|| path.clone()),
        None => path.clone(),
    };
    if let Some(start) = target.lines.start {
        shown += &format!(":{start}");
        if let Some(end) = target.lines.end.filter(|end| *end != start) {
            shown += &format!("-{end}");
        }
    }
    shown
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The cases of Paseo's own tests.
    #[test]
    fn a_path_is_relative_in_the_workspace_only() {
        let repo = "/Users/me/repo";
        for (path, workspace, expected) in [
            ("src/app.ts", repo, Some("src/app.ts")),
            ("/Users/me/repo/src/app.ts", repo, Some("src/app.ts")),
            ("/etc/hosts", repo, None),
            ("src\\app.ts", repo, Some("src/app.ts")),
            ("./src/../app.ts", repo, Some("app.ts")),
            ("../outside.ts", repo, None),
            ("src/../../outside.ts", repo, None),
            (
                r"C:\Users\Me\Repo\src\app.ts",
                r"c:\users\me\repo",
                Some("src/app.ts"),
            ),
            (r"C:\Users\Me\Repo", r"c:\users\me\repo", None),
            ("C:/src/app.ts", r"C:\", Some("src/app.ts")),
            ("/src/app.ts", "/", Some("src/app.ts")),
            ("~/notes.md", repo, None),
            ("~", repo, None),
            ("~env.ts", repo, Some("~env.ts")),
            ("src/app.ts", "repo", None),
            (repo, repo, None),
        ] {
            let found = relative_path(path, workspace);
            assert_eq!(found.as_deref(), expected, "{path} in {workspace}");
        }
    }

    #[test]
    fn a_full_path_has_the_slashes_of_its_computer() {
        assert_eq!(full_path("a/b.rs", "/w/"), "/w/a/b.rs");
        assert_eq!(full_path("a/b.rs", r"C:\w"), r"C:\w\a\b.rs");
        assert_eq!(full_path("a", "/"), "/a");
        assert_eq!(full_path(".", "/"), "/");
        assert_eq!(full_path(".", r"C:\"), r"C:\");
        for path in ["/etc/hosts", "~/a", "~"] {
            assert_eq!(full_path(path, "/w"), path);
        }
        assert_eq!(full_path("a", " "), "a");
    }

    #[test]
    fn an_agent_mentions_files_and_folders() {
        let file = |path: &str| Some(Mentioned::File(path.into()));
        let folder = |path: &str| Some(Mentioned::Folder(path.into()));
        let read = |path| mentioned(path, Some("/repo/"));
        assert_eq!(read("/repo/src//a.rs"), file("src/a.rs"));
        assert_eq!(read("'./a.rs'"), file("a.rs"));
        assert_eq!(read("/repository/a.rs"), file("/repository/a.rs"));
        assert_eq!(read("/repo"), folder("."));
        assert_eq!(read("/repo/src/"), folder("src"));
        assert_eq!(read(" "), None);
        assert_eq!(mentioned("C:/W/a", Some("c:/w")), file("a"));
        assert_eq!(mentioned("/a", Some("/")), file("a"));
    }

    #[test]
    fn a_link_shows_the_shortest_path() {
        use crate::links::Lines;
        let shown = |path: &str, start, end| {
            let target = FileTarget {
                raw: String::new(),
                path: path.into(),
                lines: Lines { start, end },
            };
            shown_path(&target, Some("/work/"))
        };
        assert_eq!(shown("/work/src/a.rs", None, None), "src/a.rs");
        assert_eq!(shown("/work/src/a.rs", Some(3), Some(3)), "src/a.rs:3");
        assert_eq!(shown("/work/src/a.rs", Some(3), Some(9)), "src/a.rs:3-9");
        assert_eq!(shown("/work", None, None), ".");
        assert_eq!(shown("/worker/a.rs", None, None), "/worker/a.rs");
        assert_eq!(shown("~/a.rs", None, None), "~/a.rs");
        let target = FileTarget {
            raw: String::new(),
            path: "C:/Users/Me/Repo/src/a.ts".into(),
            lines: Lines::default(),
        };
        assert_eq!(shown_path(&target, Some("c:\\users\\me\\repo")), "src/a.ts");
        assert_eq!(shown_path(&target, None), target.path);
    }
}
