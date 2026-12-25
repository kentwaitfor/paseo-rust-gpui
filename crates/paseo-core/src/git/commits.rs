//! The commits of a checkout, as `git log` prints them.

use std::collections::{HashMap, HashSet};

/// How many commits of the base branch are listed below those of the checkout.
pub const OF_BASE: usize = 10;

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Commit {
    pub id: String,
    pub short_id: String,
    pub author: String,
    pub date: String,
    pub subject: String,
    pub files: Vec<ChangedFile>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChangedFile {
    pub path: String,
    pub added: u32,
    pub deleted: u32,
    pub change: Option<Change>,
}

/// What happened to a file.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Change {
    Added,
    Modified,
    Deleted,
    Renamed,
}

impl Change {
    fn of(letter: u8) -> Option<Self> {
        Some(match letter {
            b'A' | b'C' => Self::Added,
            b'M' | b'T' => Self::Modified,
            b'D' => Self::Deleted,
            b'R' => Self::Renamed,
            _ => return None,
        })
    }
}

impl Commit {
    /// What to ask `git log` for.
    pub const ARGS: [&str; 9] = [
        "--root",
        "--diff-merges=first-parent",
        // What Git says about signatures would come before the commit.
        "--no-show-signature",
        "--no-relative",
        "-z",
        "--format=%x1e%H%x00%h%x00%an%x00%aI%x00%s",
        "--raw",
        "--numstat",
        "-M",
    ];

    /// Each commit has first its own fields, then what happened to its files, and then the count
    /// of their lines. A path is always read together with its record, so nothing in it can pass
    /// for something else.
    pub fn read(printed: &str) -> Vec<Self> {
        let mut commits: Vec<Self> = Vec::new();
        let mut changes = HashMap::new();
        let mut fields = printed.split('\0');
        while let Some(field) = fields.next() {
            if let Some(id) = field.strip_prefix('\x1e') {
                let mut next = || fields.next().unwrap_or_default().to_owned();
                commits.push(Self {
                    id: id.to_owned(),
                    short_id: next(),
                    author: next(),
                    date: next(),
                    subject: next(),
                    files: Vec::new(),
                });
                changes.clear();
                continue;
            }
            let Some(commit) = commits.last_mut() else {
                continue;
            };
            // A new line is between a commit and its first file.
            if field.starts_with(':') || field.starts_with("\n:") {
                let letter = field.rsplit(' ').next().unwrap_or_default();
                let letter = letter.bytes().next().unwrap_or_default();
                if matches!(letter, b'R' | b'C') {
                    fields.next();
                }
                let path = fields.next().filter(|path| !path.is_empty());
                if let (Some(path), Some(change)) = (path, Change::of(letter)) {
                    changes.insert(path, change);
                }
                continue;
            }
            if let Some((path, lines)) = Lines::read(field, &mut fields) {
                commit.files.push(ChangedFile {
                    path: path.to_owned(),
                    added: lines.added,
                    deleted: lines.deleted,
                    change: changes.get(path).copied(),
                });
            }
        }
        commits
    }
}

/// How many lines of a file changed. A file that is not text has none.
struct Lines {
    added: u32,
    deleted: u32,
}

impl Lines {
    /// Reads a record of `--numstat -z`. The two paths of a renamed file are fields of their own.
    fn read<'a>(
        field: &'a str,
        fields: &mut impl Iterator<Item = &'a str>,
    ) -> Option<(&'a str, Self)> {
        let mut parts = field.splitn(3, '\t');
        let (added, deleted, mut path) = (parts.next()?, parts.next()?, parts.next()?);
        if path.is_empty() {
            fields.next();
            path = fields.next().filter(|path| !path.is_empty())?;
        }
        let lines = match (added, deleted) {
            ("-", _) | (_, "-") => Self {
                added: 0,
                deleted: 0,
            },
            _ => Self {
                added: added.trim().parse().ok()?,
                deleted: deleted.parse().ok()?,
            },
        };
        Some((path, lines))
    }
}

/// The commits of a checkout: those since it left its base, then the latest ones of the base.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct History {
    /// The name of the base. `None` if there is nothing to compare with.
    pub base: Option<String>,
    pub own: Vec<Commit>,
    pub of_base: Vec<Commit>,
    /// The commits that no remote has.
    pub unpushed: HashSet<String>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_commits_with_their_files() {
        let printed = "\x1eaaa\0a\0Ann\x002026-01-01T00:00:00Z\0One: a\tb\0\
            \n:100644 100644 1 2 M\0a\tb.txt\0:100644 100644 1 2 R090\0old\0new\0\
            :000000 100644 0 1 A\0picture\0:100644 000000 1 0 D\0:gone\0\
            1\t2\ta\tb.txt\x003\t0\t\0old\0new\0-\t-\tpicture\x000\t4\t:gone\0\
            \x1ebbb\0b\0Bob\x002026-01-02T00:00:00Z\0\0";
        let commits = Commit::read(printed);
        let file = |path: &str, added, deleted, change| ChangedFile {
            path: path.into(),
            added,
            deleted,
            change: Some(change),
        };
        assert_eq!(commits.len(), 2);
        assert_eq!(commits[0].subject, "One: a\tb");
        let expected = [
            file("a\tb.txt", 1, 2, Change::Modified),
            file("new", 3, 0, Change::Renamed),
            file("picture", 0, 0, Change::Added),
            file(":gone", 0, 4, Change::Deleted),
        ];
        assert_eq!(commits[0].files, expected);
        let empty = Commit {
            id: "bbb".into(),
            short_id: "b".into(),
            author: "Bob".into(),
            date: "2026-01-02T00:00:00Z".into(),
            ..Commit::default()
        };
        assert_eq!(commits[1], empty);
        assert!(Commit::read("").is_empty());
    }
}
