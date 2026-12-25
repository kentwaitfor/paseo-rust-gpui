//! Branches that others offer in a pull request.

use super::Source;

/// What a pull request says about its branch, and where Git finds it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Offered {
    pub number: u64,
    /// The name of the branch in the repository that it comes from.
    pub head: String,
    /// The branch that shall get its commits. Can be empty, and then it is the main branch.
    pub base: String,
    /// Where its commits can be, the likeliest first.
    pub at: Vec<OfferedAt>,
    /// `None` if the branch is in the repository that it is offered to.
    pub fork: Option<Fork>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OfferedAt {
    pub remote: String,
    /// What the code host calls the commits, such as `refs/pull/7/head`.
    pub reference: String,
}

/// Somebody else's copy of a repository.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Fork {
    pub owner: Option<String>,
    /// Where commits for the pull request go.
    pub address: Option<String>,
    /// The branch has the same name here. Paseo does that for the forks on GitLab.
    pub keeps_name: bool,
    /// For the user, who did not say yet whether to trust it.
    pub source: Source,
}

impl Offered {
    /// The name for a local branch. That of a fork has its owner in front, because its own name can be `main`.
    pub fn local_name(&self) -> String {
        let Some(fork) = self.fork.as_ref().filter(|fork| !fork.keeps_name) else {
            return self.head.clone();
        };
        match fork.owner.as_deref().and_then(plain_owner) {
            Some(owner) => format!("{owner}/{}", self.head),
            None => format!("pr-{}/{}", self.number, self.head),
        }
    }

    /// Where the commits are kept if nobody wants the branch itself.
    pub fn aside(&self) -> String {
        format!("refs/paseo/change-requests/{}", self.number)
    }

    /// The branch that a new one on top of this is compared with. That of a fork is not in this repository.
    pub fn next_base(&self) -> &str {
        match self.fork {
            Some(_) => &self.base,
            None => &self.head,
        }
    }
}

/// The part of a branch name that stands for the owner of a fork. `None` if Git would not take it.
fn plain_owner(owner: &str) -> Option<String> {
    let owner = owner.trim().to_lowercase();
    let letter = |byte: &u8| byte.is_ascii_lowercase() || byte.is_ascii_digit();
    let starts_well = owner.as_bytes().first().is_some_and(letter);
    let all = owner.bytes();
    let has_only_known = all
        .into_iter()
        .all(|byte| letter(&byte) || matches!(byte, b'_' | b'.' | b'-'));
    let is_refused = owner.contains("..") || owner.ends_with('.') || owner.ends_with(".lock");
    (starts_well && has_only_known && !is_refused).then_some(owner)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn offered(owner: Option<&str>) -> Offered {
        Offered {
            number: 7,
            head: "fix/it".into(),
            base: "main".into(),
            at: vec![],
            fork: Some(Fork {
                owner: owner.map(str::to_owned),
                address: None,
                keeps_name: false,
                source: Source::of_pull_request("github", 7, "ann/app").unwrap(),
            }),
        }
    }

    #[test]
    fn the_branch_of_a_fork_has_its_owner_in_front() {
        let cases = [
            (Some(" Ann-B "), "ann-b/fix/it"),
            (Some("a.b_c"), "a.b_c/fix/it"),
            (Some("-ann"), "pr-7/fix/it"),
            (Some("ann.lock"), "pr-7/fix/it"),
            (Some("a..b"), "pr-7/fix/it"),
            (Some("ann."), "pr-7/fix/it"),
            (Some("änn"), "pr-7/fix/it"),
            (Some(""), "pr-7/fix/it"),
            (None, "pr-7/fix/it"),
        ];
        for (owner, name) in cases {
            assert_eq!(offered(owner).local_name(), name, "{owner:?}");
        }
        assert_eq!(offered(None).next_base(), "main");
        let own = Offered {
            fork: None,
            ..offered(None)
        };
        assert_eq!((&*own.local_name(), own.next_base()), ("fix/it", "fix/it"));
    }
}
