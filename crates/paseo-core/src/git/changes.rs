//! Which files changed between two states of a repository.

use std::collections::HashMap;

use super::Change;

/// A file that is different on the two sides.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    pub path: String,
    /// Where a renamed file was before.
    pub old_path: Option<String>,
    pub change: Change,
    pub is_text: bool,
    pub added: u32,
    pub deleted: u32,
    /// What Git says about the two files, such as their hashes. Empty for one that it does not know.
    pub facts: String,
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("Missing diff statistics for {path}")]
pub struct NotCounted {
    path: String,
}

impl Entry {
    /// Reads what `git diff` prints with `--raw -z` and with `--numstat -z`. If changed spaces do
    /// not count, a file with nothing else changed is only in the first, and is left out.
    pub fn read(
        raw: &str,
        counts: &str,
        are_spaces_ignored: bool,
    ) -> Result<Vec<Self>, NotCounted> {
        let counts = Counts::read(counts);
        let mut entries = Vec::new();
        let mut fields = raw.split('\0');
        while let Some(header) = fields.next().filter(|field| !field.is_empty()) {
            let code = header
                .split(' ')
                .nth(4)
                .and_then(|code| code.chars().next());
            let mut next = || fields.next().unwrap_or_default().to_owned();
            let mut path = next();
            let mut old_path = None;
            if matches!(code, Some('R' | 'C')) {
                old_path = Some(std::mem::replace(&mut path, next()));
            }
            let Some(counted) = counts.get(path.as_str()) else {
                if are_spaces_ignored {
                    continue;
                }
                return Err(NotCounted { path });
            };
            entries.push(Self {
                change: match code {
                    Some('A') => Change::Added,
                    Some('D') => Change::Deleted,
                    _ if old_path.is_some() => Change::Renamed,
                    _ => Change::Modified,
                },
                path,
                old_path,
                is_text: counted.is_text,
                added: counted.added,
                deleted: counted.deleted,
                facts: header.to_owned(),
            });
        }
        Ok(entries)
    }

    /// The mode and the hash of the file on the old side. `None` if it is not there.
    pub fn facts_before(&self) -> Option<(&str, &str)> {
        let mut facts = self.facts.split(' ');
        let (mode, hash) = (facts.next()?, facts.nth(1)?);
        (self.change != Change::Added).then_some((mode, hash))
    }

    /// Whether it is a repository inside this one.
    pub fn is_module(&self) -> bool {
        let mut modes = self.facts.trim_start_matches(':').split(' ').take(2);
        modes.any(|mode| mode == "160000")
    }

    /// Where the file is on the old side.
    pub fn path_before(&self) -> &str {
        self.old_path.as_deref().unwrap_or(&self.path)
    }
}

struct Counts {
    is_text: bool,
    added: u32,
    deleted: u32,
}

impl Counts {
    fn read(printed: &str) -> HashMap<&str, Self> {
        let mut found = HashMap::new();
        let mut fields = printed.split('\0');
        while let Some(field) = fields.next().filter(|field| !field.is_empty()) {
            let mut parts = field.splitn(3, '\t');
            let mut next = || parts.next().unwrap_or_default();
            let (added, deleted, mut path) = (next(), next(), next());
            if path.is_empty() {
                // The two paths of a renamed file are fields of their own.
                fields.next();
                path = fields.next().unwrap_or_default();
            }
            let counts = Self {
                is_text: added != "-",
                added: added.parse().unwrap_or(0),
                deleted: deleted.parse().unwrap_or(0),
            };
            found.insert(path, counts);
        }
        found
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn joins_what_happened_with_the_counted_lines() {
        let raw = ":100644 100644 1 2 M\0a\tb\0:100644 100644 1 2 R090\0old\0new\0\
            :000000 100644 0 1 A\0picture\0:100644 000000 1 0 D\0gone\0";
        let counts = "1\t2\ta\tb\x003\t0\t\0old\0new\0-\t-\tpicture\x000\t4\tgone\0";
        let entry = |path: &str, change, added, deleted, facts: &str| Entry {
            path: path.into(),
            facts: facts.into(),
            old_path: None,
            change,
            is_text: true,
            added,
            deleted,
        };
        let expected = [
            entry("a\tb", Change::Modified, 1, 2, ":100644 100644 1 2 M"),
            Entry {
                old_path: Some("old".into()),
                ..entry("new", Change::Renamed, 3, 0, ":100644 100644 1 2 R090")
            },
            Entry {
                is_text: false,
                ..entry("picture", Change::Added, 0, 0, ":000000 100644 0 1 A")
            },
            entry("gone", Change::Deleted, 0, 4, ":100644 000000 1 0 D"),
        ];
        assert_eq!(Entry::read(raw, counts, false).unwrap(), expected);
        let facts = expected.each_ref().map(Entry::facts_before);
        assert_eq!(facts[..2], [Some((":100644", "1")); 2]);
        assert_eq!(facts[2..], [None, Some((":100644", "1"))]);
        assert_eq!(expected[1].path_before(), "old");
        assert_eq!(expected[0].path_before(), "a\tb");
    }

    #[test]
    fn a_file_that_was_not_counted_has_only_other_spaces() {
        let raw = ":100644 100644 1 2 M\0a\0";
        assert_eq!(Entry::read(raw, "", true).unwrap(), []);
        let error = Entry::read(raw, "", false).unwrap_err();
        assert_eq!(error.to_string(), "Missing diff statistics for a");
    }
}
