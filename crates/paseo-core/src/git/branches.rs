use std::collections::HashMap;

use super::{HEADS, REMOTES};
use crate::names::by_language;

const ORIGIN: &str = "origin/";
const LONGEST_NAME: usize = 100;
/// Paseo tries no more names than this.
const MOST_SIMILAR: usize = 50;
const MOST: usize = 200;
const USUAL: usize = 50;

/// The name of a branch without where it is. `None` if this names no branch.
pub fn plain_name(name: &str) -> Option<&str> {
    let name = name.trim();
    let of_remote = name.strip_prefix(REMOTES);
    let name = name.strip_prefix(HEADS).or(of_remote).unwrap_or(name);
    let name = name.strip_prefix(ORIGIN).unwrap_or(name);
    (!matches!(name, "" | "HEAD" | "origin")).then_some(name)
}

/// Why a branch may not get a new name. Git would allow more.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum BadName {
    #[error("Branch name cannot be empty")]
    Empty,
    #[error("Branch name too long (max 100 characters)")]
    TooLong,
    #[error(
        "Branch name must contain only lowercase letters, numbers, hyphens, and forward slashes"
    )]
    OddLetters,
    #[error("Branch name cannot start or end with a hyphen")]
    HyphenOutside,
    #[error("Branch name cannot have consecutive hyphens")]
    TwoHyphens,
}

/// A name that a user may give to a branch.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewName(pub(super) String);

impl NewName {
    pub fn new(name: &str) -> Result<Self, BadName> {
        let is_fine = |byte: u8| matches!(byte, b'a'..=b'z' | b'0'..=b'9' | b'-' | b'/');
        if name.is_empty() {
            Err(BadName::Empty)
        } else if name.encode_utf16().count() > LONGEST_NAME {
            Err(BadName::TooLong)
        } else if !name.bytes().all(is_fine) {
            Err(BadName::OddLetters)
        } else if name.starts_with('-') || name.ends_with('-') {
            Err(BadName::HyphenOutside)
        } else if name.contains("--") {
            Err(BadName::TwoHyphens)
        } else {
            Ok(Self(name.to_owned()))
        }
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// This name and similar ones, for when a branch has it already. `before` is the name that the branch has
    /// now.
    pub fn and_similar(&self, before: &str) -> impl Iterator<Item = Self> {
        let numbered = (2..=MOST_SIMILAR).map(|number| Self(format!("{}-{number}", self.0)));
        let others = numbered.filter(move |name| name.0 != before);
        std::iter::once(self.clone()).chain(others)
    }
}

/// A branch to choose from.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Suggestion {
    pub name: String,
    /// When its last commit was made, in seconds since 1970.
    pub time: i64,
    /// The commit of the local branch.
    pub local: Option<String>,
    /// The commit that the remote had when Git last looked.
    pub remote: Option<String>,
}

/// What to look for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Search<'a> {
    pub text: &'a str,
    pub limit: Option<i64>,
}

struct Known<'a> {
    name: &'a str,
    time: i64,
    commit: &'a str,
}

impl Suggestion {
    /// What to ask `git for-each-ref` for.
    pub const FORMAT: &str = "%(refname)%09%(committerdate:unix)%09%(objectname)";

    /// Finds branches by their plain names. One that is also on `origin` is listed once.
    pub fn find(printed: &str, search: Search<'_>) -> Vec<Self> {
        let of_origin = format!("{REMOTES}{ORIGIN}");
        let mut found: HashMap<&str, Self> = HashMap::new();
        for known in read(printed) {
            let is_local = known.name.starts_with(HEADS);
            if !is_local && !known.name.starts_with(&of_origin) {
                continue;
            }
            let Some(name) = plain_name(known.name) else {
                continue;
            };
            let branch = found.entry(name).or_insert_with(|| Self {
                name: name.to_owned(),
                time: known.time,
                ..Self::default()
            });
            branch.time = branch.time.max(known.time);
            let commit = match is_local {
                true => &mut branch.local,
                false => &mut branch.remote,
            };
            *commit = Some(known.commit.to_owned());
        }
        let text = search.text.trim().to_lowercase();
        let text = plain_name(&text).unwrap_or(&text);
        let found = found.into_values();
        let mut found: Vec<Self> = found
            .filter(|branch| branch.name.to_lowercase().contains(text))
            .collect();
        found.sort_by(|a, b| {
            let begins = |branch: &Self| branch.name.to_lowercase().starts_with(text);
            let first = begins(b).cmp(&begins(a));
            first.then_with(|| a.compare(b))
        });
        found.truncate(search.most());
        found
    }

    /// Finds branches of all remotes by their whole names.
    pub fn find_whole(printed: &str, search: Search<'_>) -> Vec<Self> {
        let text = search.text.trim().to_lowercase();
        let known = read(printed)
            .filter(|known| !known.name.ends_with("/HEAD"))
            .filter(|known| known.name.to_lowercase().contains(&text));
        let found = known.filter_map(|known| {
            let commit = Some(known.commit.to_owned());
            let (local, remote) = match known.name.starts_with(HEADS) {
                true => (commit, None),
                false if known.name.starts_with(REMOTES) => (None, commit),
                false => return None,
            };
            Some(Self {
                name: known.name.to_owned(),
                time: known.time,
                local,
                remote,
            })
        });
        let mut found: Vec<Self> = found.collect();
        found.sort_by(Self::compare);
        found.truncate(search.most());
        found
    }

    /// The newest first.
    fn compare(&self, other: &Self) -> std::cmp::Ordering {
        let by_time = other.time.cmp(&self.time);
        by_time.then_with(|| by_language(&self.name, &other.name))
    }
}

impl Search<'_> {
    fn most(&self) -> usize {
        let limit = self.limit.map(|limit| usize::try_from(limit).unwrap_or(1));
        limit.unwrap_or(USUAL).clamp(1, MOST)
    }
}

fn read(printed: &str) -> impl Iterator<Item = Known<'_>> {
    printed.lines().filter_map(|line| {
        let mut parts = line.trim().split('\t');
        Some(Known {
            name: parts.next().filter(|name| !name.is_empty())?,
            time: parts.next()?.parse().unwrap_or(0),
            commit: parts.next().filter(|commit| !commit.is_empty())?,
        })
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const PRINTED: &str = "refs/heads/main\t5\t1a\nrefs/heads/fix/main\t9\t2b\nrefs/heads/old\t1\t3c\n\
        refs/remotes/origin/HEAD\t7\t4d\nrefs/remotes/origin/main\t7\t4d\n\
        refs/remotes/origin/New\t7\t5e\nrefs/remotes/up/main\t8\t6f\n";

    fn names(found: &[Suggestion]) -> Vec<&str> {
        found.iter().map(|branch| branch.name.as_str()).collect()
    }

    fn search(text: &str) -> Search<'_> {
        Search { text, limit: None }
    }

    #[test]
    fn a_name_says_nothing_about_the_place() {
        for name in [
            "a/b",
            " origin/a/b",
            "refs/heads/a/b",
            "refs/remotes/origin/a/b",
        ] {
            assert_eq!(plain_name(name), Some("a/b"), "{name}");
        }
        assert_eq!(plain_name("refs/remotes/up/a"), Some("up/a"));
        for name in ["", " ", "HEAD", "origin", "origin/HEAD", "refs/heads/"] {
            assert_eq!(plain_name(name), None, "{name}");
        }
    }

    #[test]
    fn new_names_are_simple() {
        assert_eq!(NewName::new("fix/a-1").unwrap().as_str(), "fix/a-1");
        let long = "a".repeat(101);
        let bad = [
            ("", BadName::Empty),
            (&long, BadName::TooLong),
            ("Fix", BadName::OddLetters),
            ("a_b", BadName::OddLetters),
            ("-a", BadName::HyphenOutside),
            ("a-", BadName::HyphenOutside),
            ("a--b", BadName::TwoHyphens),
        ];
        for (name, reason) in bad {
            assert_eq!(NewName::new(name), Err(reason), "{name}");
        }
    }

    #[test]
    fn a_branch_that_is_also_on_origin_is_listed_once() {
        let found = Suggestion::find(PRINTED, search(""));
        assert_eq!(names(&found), ["fix/main", "main", "New", "old"]);
        assert_eq!((found[1].time, found[1].local.as_deref()), (7, Some("1a")));
        assert_eq!(found[1].remote.as_deref(), Some("4d"));
        assert_eq!((&found[2].local, &found[3].remote), (&None, &None));
    }

    #[test]
    fn names_that_begin_with_the_text_come_first() {
        let found = Suggestion::find(PRINTED, search(" Origin/MAIN "));
        assert_eq!(names(&found), ["main", "fix/main"]);
        for (limit, count) in [(2, 2), (-3, 1), (0, 1), (900, 4)] {
            let limit = Some(limit);
            let found = Suggestion::find(PRINTED, Search { text: "", limit });
            assert_eq!(found.len(), count);
        }
    }

    #[test]
    fn whole_names_tell_the_remotes_apart() {
        let found = Suggestion::find_whole(PRINTED, search("MAIN"));
        let main = [
            "heads/fix/main",
            "remotes/up/main",
            "remotes/origin/main",
            "heads/main",
        ];
        let main = main.map(|name| format!("refs/{name}"));
        assert_eq!(names(&found), main);
        assert!(found[1].local.is_none() && found[1].remote.is_some());
    }

    #[test]
    fn similar_names_have_numbers() {
        let name = NewName::new("fix").unwrap();
        let all: Vec<_> = name.and_similar("fix-3").map(|name| name.0).collect();
        assert_eq!(all[..3], ["fix", "fix-2", "fix-4"]);
        assert_eq!((all.len(), all.last().unwrap().as_str()), (49, "fix-50"));
    }
}
