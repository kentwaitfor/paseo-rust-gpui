use serde::Deserialize;
use serde_json::Value;

use super::{Config, HEADS, branch_name};
use crate::remotes::{Address, Repository, is_github};

/// The branch of a remote that has the commits of a checkout. A pull request starts there.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Head {
    pub branch: String,
    /// Who has the repository with that branch, if it is not the one at `origin`.
    pub owner: Option<String>,
}

impl Head {
    fn here(branch: &str) -> Self {
        Self {
            branch: branch.to_owned(),
            owner: None,
        }
    }
}

/// What the note about a worktree says about its pull request.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Hint {
    head_ref: String,
    head_repository_owner: Option<String>,
    /// The branch that the hint is about. Old notes do not have it.
    local_branch_name: Option<String>,
    change_request_number: Option<u64>,
}

impl Hint {
    fn read(note: &Value) -> Option<Self> {
        Self::deserialize(note.get("changeRequestLookupTarget")?).ok()
    }

    fn is_about(&self, branch: &str) -> bool {
        match (&self.local_branch_name, &self.head_repository_owner) {
            (Some(name), _) => name == branch,
            (None, Some(owner)) => is_named_after(branch, owner.trim(), &self.head_ref),
            (None, None) => branch == self.head_ref,
        }
    }
}

/// Where the commits of `branch` are on a remote. `base` is the full name of the branch that it is compared with,
/// and `note` is Paseo's own about this worktree.
pub fn head(config: &Config, branch: &str, base: Option<&str>, note: Option<&Value>) -> Head {
    let base = base.map(branch_name);
    let followed = followed(config, branch, base);
    let hint = note.and_then(Hint::read);
    if let Some(hint) = hint.filter(|hint| hint.is_about(branch)) {
        // A hint without a pull request can be older than the first push.
        let is_open = hint.change_request_number.is_none() && followed.branch == hint.head_ref;
        let owner = hint
            .head_repository_owner
            .or(followed.owner.filter(|_| is_open));
        return Head {
            branch: hint.head_ref,
            owner,
        };
    }
    if followed == Head::here(branch) {
        return pushed(config, branch, base).unwrap_or(followed);
    }
    followed
}

/// The branch that this one follows.
fn followed(config: &Config, branch: &str, base: Option<&str>) -> Head {
    let own = Head::here(branch);
    let remote = config.of_branch(branch, "remote");
    let merge = config.of_branch(branch, "merge");
    let merge = merge.and_then(|merge| merge.strip_prefix(HEADS));
    let (Some(remote), Some(there)) = (remote, merge.filter(|there| !there.is_empty())) else {
        return own;
    };
    let read = |address: &str| Address::read(address)?.repository();
    let owner = other_owner(config, remote, read);
    // A new branch often follows the one that it started from.
    let is_named = branch == there
        || owner
            .as_deref()
            .is_some_and(|owner| is_named_after(branch, owner, there));
    if base == Some(there) && !is_named {
        return own;
    }
    Head {
        branch: there.to_owned(),
        owner,
    }
}

/// The branch that a push goes to, if the user set another name for it.
fn pushed(config: &Config, branch: &str, base: Option<&str>) -> Option<Head> {
    let remote = config.of_branch(branch, "pushRemote")?;
    let to = config.of_remote(remote, "push")?;
    let to = to.trim_start_matches('+').strip_prefix("HEAD:")?;
    let to = to.strip_prefix(HEADS)?.trim();
    if to.is_empty() || to == branch {
        return None;
    }
    let read = |address: &str| {
        let address = Address::read(address).filter(|address| is_github(&address.host))?;
        address.repository()
    };
    let owner = other_owner(config, remote, read);
    (base != Some(to) || owner.is_some()).then(|| Head {
        branch: to.to_owned(),
        owner,
    })
}

/// Who has the repository of a remote, unless it is the same as at `origin`.
fn other_owner(
    config: &Config,
    remote: &str,
    read: impl Fn(&str) -> Option<Repository>,
) -> Option<String> {
    // Git also takes an address in the place of a remote's name.
    let there = read(config.of_remote(remote, "url").unwrap_or(remote))?;
    let origin = config.of_remote("origin", "url").and_then(read);
    match origin.is_some_and(|origin| origin.is(&there)) {
        true => None,
        false => Some(there.owner),
    }
}

/// Whether a branch has the name that Paseo and `gh` give to a copy of somebody's branch.
fn is_named_after(branch: &str, owner: &str, there: &str) -> bool {
    let by = |owner: &str| branch == format!("{owner}/{there}");
    by(owner) || by(&owner.to_lowercase())
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    const REMOTES: [&str; 2] = [
        "remote.origin.url\nhttps://github.com/Team/app.git",
        "remote.kim.url\nhttps://github.com/Kim/app",
    ];

    /// The head of the branch `work`, with `main` as its base.
    fn of(branch: &str, settings: &[&str], note: Option<&Value>) -> (String, Option<String>) {
        let config = Config::read(&[&REMOTES, settings].concat().join("\0"));
        let found = head(&config, branch, Some("refs/remotes/origin/main"), note);
        (found.branch, found.owner)
    }

    fn is(branch: &str, owner: Option<&str>) -> (String, Option<String>) {
        (branch.into(), owner.map(Into::into))
    }

    #[test]
    fn a_branch_can_have_another_name_on_the_remote() {
        assert_eq!(of("work", &[], None), is("work", None));
        let follows = |remote: &str, there: &str| {
            [
                format!("branch.work.remote\n{remote}"),
                format!("branch.work.merge\nrefs/heads/{there}"),
            ]
        };
        for (remote, there, expected) in [
            ("origin", "other", is("other", None)),
            ("kim", "other", is("other", Some("Kim"))),
            // It only started there.
            ("origin", "main", is("work", None)),
            ("kim", "main", is("work", None)),
            ("https://github.com/lee/app", "x", is("x", Some("lee"))),
            ("https://github.com/team/APP", "x", is("x", None)),
        ] {
            let follows = follows(remote, there);
            let settings: Vec<&str> = follows.iter().map(String::as_str).collect();
            assert_eq!(of("work", &settings, None), expected, "{remote} {there}");
        }
        let settings = [
            "branch.kim/main.remote\nkim",
            "branch.kim/main.merge\nrefs/heads/main",
        ];
        assert_eq!(of("kim/main", &settings, None), is("main", Some("Kim")));
    }

    #[test]
    fn a_push_can_go_to_another_name() {
        let to = |there: &str| format!("remote.kim.push\n+HEAD:refs/heads/{there}");
        let settings = |there: &str| [to(there), "branch.work.pushRemote\nkim".to_owned()];
        for (there, expected) in [
            ("other", is("other", Some("Kim"))),
            ("main", is("main", Some("Kim"))),
            ("work", is("work", None)),
        ] {
            let settings = settings(there);
            let settings: Vec<&str> = settings.iter().map(String::as_str).collect();
            assert_eq!(of("work", &settings, None), expected, "{there}");
        }
    }

    #[test]
    fn a_note_counts_more_while_the_branch_is_the_same() {
        let settings = [
            "branch.work.remote\nkim",
            "branch.work.merge\nrefs/heads/there",
        ];
        let note = |target: Value| json!({ "version": 1, "changeRequestLookupTarget": target });
        let said = |target: Value| of("work", &settings, Some(&note(target)));
        let here = json!({ "headRef": "work", "localBranchName": "work" });
        assert_eq!(said(here), is("work", None));
        let there = json!({ "headRef": "there", "localBranchName": "work" });
        assert_eq!(said(there), is("there", Some("Kim")));
        let numbered =
            json!({ "headRef": "there", "localBranchName": "work", "changeRequestNumber": 7 });
        assert_eq!(said(numbered), is("there", None));
        let other = json!({ "headRef": "x", "localBranchName": "before" });
        assert_eq!(said(other), is("there", Some("Kim")));
        let old = note(json!({ "headRef": "x", "headRepositoryOwner": "Kim" }));
        assert_eq!(of("kim/x", &[], Some(&old)), is("x", Some("Kim")));
        assert_eq!(of("x", &[], Some(&old)), is("x", None));
    }
}
