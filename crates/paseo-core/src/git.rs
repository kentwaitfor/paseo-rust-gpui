//! What a repository says about a checkout: its branch, the branch it is compared with, and where
//! pull and push go. The rules read what Git printed, and never run it.

mod branches;
mod changes;
mod commands;
mod commits;
mod config;
mod fetching;
mod heads;
mod includes;
mod lines;
mod making;
mod metadata;
mod news;
mod note;
mod offered;
mod patch;
pub mod provenance;
mod push;
mod refs;
mod stashes;
mod status;
mod turns;
pub mod wording;
mod worktrees;

pub use branches::{BadName, NewName, Search, Suggestion, plain_name};
pub use changes::{Entry, NotCounted};
pub use commands::reaches_out;
pub use commits::{Change, ChangedFile, Commit, History, OF_BASE};
pub use config::Config;
pub use fetching::{Fetched, Fetching, Next};
pub use heads::{Head, head};
pub use includes::{BadPath, INCLUDES, Includes, steps};
pub use lines::{Lines, count_lines, looks_binary};
pub use making::{Wanted, folder_name, free_name};
pub use metadata::{Followed, SILENT};
pub use news::{BadNews, Moved, News};
pub use note::{BadNote, LONGEST_NOTE, NOTE, Note, Source};
pub use offered::{Fork, Offered, OfferedAt};
pub use patch::{Hunk, Line, LineKind, Side, Span, path_of, sections};
pub use push::{Place, Push, Refusal, pull_remote, push};
pub use refs::{
    BadStart, Base, BaseBranch, Basis, Compared, From, Named, OtherBase, Refs, Start, Update,
    is_apart,
};
pub use stashes::{Maker, Stash};
pub use status::{Status, Tracking, Upstream};
pub use turns::{Limits, Turn, Turns, Urgency};
pub use worktrees::Worktree;

const HEADS: &str = "refs/heads/";
const REMOTES: &str = "refs/remotes/";
const TAGS: &str = "refs/tags/";

/// The remote that a branch without one is sent to.
pub const PUBLISH_REMOTE: &str = "origin";

/// How many commits only one of two branches has.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Distance {
    pub ahead: u32,
    pub behind: u32,
}

/// The name to show for a branch. It says nothing about which remote the branch is on, and a
/// remote with a slash in its name is cut in the wrong place, as in Paseo.
pub fn branch_name(reference: &str) -> &str {
    let reference = reference.trim();
    if let Some(branch) = reference.strip_prefix(HEADS) {
        return branch;
    }
    if let Some(rest) = reference.strip_prefix(REMOTES) {
        return rest.split_once('/').map_or(rest, |(_, branch)| branch);
    }
    reference.strip_prefix("origin/").unwrap_or(reference)
}

/// Longest first, so that `team/company` claims its branches before `team` does.
fn sorted_remotes<'a>(names: impl Iterator<Item = &'a str>) -> Vec<String> {
    let mut names: Vec<String> = names.map(str::to_owned).collect();
    names.sort_by(|a, b| b.len().cmp(&a.len()).then_with(|| a.cmp(b)));
    names.dedup();
    names
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_a_branch_without_its_remote() {
        for (reference, name) in [
            ("refs/heads/feature/a", "feature/a"),
            ("refs/remotes/upstream/main", "main"),
            ("refs/remotes/team/company/main", "company/main"),
            ("origin/main", "main"),
            ("upstream/main", "upstream/main"),
        ] {
            assert_eq!(branch_name(reference), name);
        }
    }

    #[test]
    fn puts_long_remote_names_first() {
        let names = ["b", "team", "team/company", "a", "b"];
        let sorted = sorted_remotes(names.into_iter());
        assert_eq!(sorted, ["team/company", "team", "a", "b"]);
    }
}
