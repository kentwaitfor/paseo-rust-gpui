use std::collections::{BTreeMap, BTreeSet};

use super::{HEADS, REMOTES, TAGS, Tracking, branch_name, sorted_remotes};

/// Branch names that projects commonly use for their main branch, most common first.
pub(super) const USUAL: [&str; 4] = ["main", "master", "trunk", "develop"];

/// Remotes that Paseo adds for a single pull request.
const OF_PULL_REQUESTS: &str = "paseo-pr-";

/// The branches that a copy of a repository knows, its own and those of its remotes.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Refs {
    known: BTreeSet<String>,
    /// The remote branch that a local one stands for, because both have the same name.
    twins: BTreeMap<String, String>,
    follows: BTreeMap<String, Tracking>,
    /// The main branch of each remote that has said which one it is.
    main: BTreeMap<String, String>,
    remotes: Vec<String>,
    /// What Paseo wrote down as the base of the worktree that is checked out here.
    kept: Option<String>,
}

/// What a checkout is compared with, for those who show it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Basis {
    /// The full name that Paseo wrote down, or else the name of the main branch.
    pub name: String,
    /// `None` for a tag or a commit, and for a branch of a remote that is gone.
    pub branch: Option<BaseBranch>,
    pub from: From,
}

/// Somebody asked for another base than the one that Paseo wrote down. Either of them can be the wrong one.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("Base ref mismatch: stored {kept}, requested {asked}")]
pub struct OtherBase {
    kept: String,
    asked: String,
}

/// The main branch of a repository.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Base {
    /// The full name, such as `refs/remotes/origin/main`.
    pub reference: String,
    pub branch: String,
}

/// The branch that a base stands for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BaseBranch {
    pub remote: Option<String>,
    pub branch: String,
    /// The checkout is on this branch itself.
    pub is_current: bool,
}

/// A reference, and the name to show for it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Named {
    pub reference: String,
    pub name: String,
}

/// What a branch name stands for when commits are compared with it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Compared {
    With(Named),
    /// The one that has more commits of its own, and the local one if both have as many.
    Newest {
        local: Named,
        origin: Named,
    },
}

/// Where the changes of a checkout are counted from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum From {
    Branch(String),
    /// No branch has this name, but it can be a tag or a commit.
    Commit(String),
    Missing(String),
}

/// What to bring into a checkout to have it up to date.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Update {
    Branch(Compared),
    /// No branch has this name, but it can be a tag or a commit.
    Commit(String),
    Missing(String),
}

/// Where a new branch starts.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Start {
    Branch(String),
    /// The full name of a tag, if there is one.
    Tag(String),
    /// No branch has this name, but it can be a tag or a commit.
    Other(String),
}

/// Why no branch can start there.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum BadStart {
    #[error("Base branch is required")]
    Empty,
    #[error("Base branch not found: {0}")]
    Unknown(String),
}

/// Whether a name stands for a commit for good.
fn is_commit(name: &str) -> bool {
    let is_hex = name.bytes().all(|byte| byte.is_ascii_hexdigit());
    name.starts_with(TAGS) || (is_hex && (40..=64).contains(&name.len()))
}

impl Refs {
    /// What to ask `git for-each-ref` for, about `refs/heads/` and `refs/remotes/`.
    pub const FORMAT: &str = "%(refname)%00%(symref)%00%(upstream)%00%(upstream:remoteref)%00%(objectname)%00%(upstream:track,nobracket)";

    pub fn read(printed: &str, remotes: &str) -> Self {
        let mut refs = Self {
            remotes: sorted_remotes(remotes.lines().filter(|name| !name.is_empty())),
            ..Self::default()
        };
        let mut stand_ins = Vec::new();
        for line in printed.lines() {
            let mut parts = line.split('\0');
            let mut next = || parts.next().unwrap_or_default();
            let (name, stands_for, upstream, there, _, distance) =
                (next(), next(), next(), next(), next(), next());
            if name.is_empty() {
                continue;
            }
            refs.known.insert(name.to_owned());
            if !stands_for.is_empty() {
                stand_ins.push((name, stands_for));
            }
            // Git also tracks where a branch started, which says nothing about what it stands for.
            if !upstream.is_empty() && there == name {
                refs.twins.insert(name.to_owned(), upstream.to_owned());
            }
            if name.starts_with(HEADS) {
                let tracking = Tracking {
                    reference: upstream.to_owned(),
                    distance: distance.to_owned(),
                };
                refs.follows.insert(name.to_owned(), tracking);
            }
        }
        for (name, main) in stand_ins {
            let remote = name.strip_prefix(REMOTES);
            let remote = remote.and_then(|name| name.strip_suffix("/HEAD"));
            let remote = remote.filter(|remote| !remote.starts_with(OF_PULL_REQUESTS));
            if let Some(remote) = remote
                && main.starts_with(REMOTES)
                && refs.known.contains(main)
            {
                refs.main.insert(remote.to_owned(), main.to_owned());
            }
        }
        refs
    }

    /// Counts everything in this checkout from `base`, which Paseo wrote down for it.
    pub fn with_kept(mut self, base: Option<String>) -> Self {
        self.kept = base;
        self
    }

    pub fn kept(&self) -> Option<&str> {
        self.kept.as_deref()
    }

    /// What `named` means here. A base that Paseo wrote down is the only one for its worktree.
    pub fn asked<'a>(&'a self, named: Option<&'a str>) -> Result<Option<&'a str>, OtherBase> {
        let Some(kept) = self.kept() else {
            return Ok(named);
        };
        let other = named.filter(|named| !named.is_empty());
        let other = other.filter(|named| kept != *named && branch_name(kept.trim()) != *named);
        other.map_or(Ok(Some(kept)), |asked| {
            Err(OtherBase {
                kept: kept.to_owned(),
                asked: asked.to_owned(),
            })
        })
    }

    /// What a checkout of `current` is compared with. `None` if there is nothing.
    pub fn basis(&self, current: Option<&str>) -> Option<Basis> {
        let Some(kept) = self.kept() else {
            let main = self.base(current)?;
            return Some(Basis {
                branch: Some(main.branch(current)),
                from: self.find(main.reference),
                name: main.branch,
            });
        };
        let (remote, branch) = match self.on_remote(kept) {
            Some((remote, branch)) => (Some(remote.to_owned()), Some(branch)),
            None => (
                None,
                kept.strip_prefix(HEADS)
                    .or((!kept.starts_with("refs/")).then_some(kept)),
            ),
        };
        let branch = branch
            .filter(|_| !is_commit(kept))
            .map(|branch| BaseBranch {
                branch: branch.to_owned(),
                is_current: match &remote {
                    None => current == Some(branch),
                    Some(_) => current.is_some_and(|current| self.twin(current) == Some(kept)),
                },
                remote,
            });
        Some(Basis {
            name: kept.to_owned(),
            branch,
            from: self.find(kept.to_owned()),
        })
    }

    /// What Git says about the branch that a local one follows.
    pub fn tracking(&self, branch: &str) -> Tracking {
        let known = self.follows.get(&format!("{HEADS}{branch}"));
        known.cloned().unwrap_or_default()
    }

    /// The repository's main branch, as well as it can be told. `current` is the branch that is
    /// checked out.
    pub fn base(&self, current: Option<&str>) -> Option<Base> {
        let reference = self.main_branch(current)?;
        let branch = match self.on_remote(&reference) {
            Some((_, branch)) => branch,
            None => branch_name(&reference),
        };
        Some(Base {
            branch: branch.to_owned(),
            reference,
        })
    }

    /// What to bring into a checkout to have it up to date with `named`, or else with its base. `None`
    /// if there is none.
    pub fn update_from(&self, named: Option<&str>) -> Result<Option<Update>, OtherBase> {
        let named = self.asked(named)?;
        if named == Some("") {
            return Ok(None);
        }
        Ok(self.update(named))
    }

    fn update(&self, named: Option<&str>) -> Option<Update> {
        let main = self.main_if_none_kept();
        let main = main.filter(|main| named.is_none_or(|named| named == main.branch));
        let name = match (main, named) {
            // The local branch can be newer than the one of `origin`, so the name alone counts there.
            (Some(main), _) if main.reference.starts_with("refs/remotes/origin/") => main.branch,
            (Some(main), _) => main.reference,
            (None, named) => named?.to_owned(),
        };
        if is_commit(&name) {
            return Some(Update::Commit(name));
        }
        if name.starts_with(HEADS) || name.starts_with(REMOTES) {
            return Some(match self.known.contains(&name) {
                true => Update::Branch(Compared::With(Named {
                    reference: name.clone(),
                    name,
                })),
                false => Update::Missing(name),
            });
        }
        let found = self.compared(name.trim());
        Some(found.map_or(Update::Commit(name), Update::Branch))
    }

    /// The local branch that gets the commits of another one if they are merged into `base`. `None` if `base`
    /// is no branch of this repository or of `origin`.
    pub fn target<'a>(&self, base: &'a str) -> Option<&'a str> {
        let (remote, branch) = self.named(base)?;
        remote
            .is_none_or(|remote| remote == "origin")
            .then_some(branch)
    }

    /// The branch that gets the commits of a pull request for `base`. `None` if `base` is no branch.
    pub fn request_target<'a>(&self, base: &'a str) -> Option<&'a str> {
        self.named(base).map(|(_, branch)| branch)
    }

    /// The remote and the branch that `base` names.
    fn named<'a>(&self, base: &'a str) -> Option<(Option<&str>, &'a str)> {
        if is_commit(base) {
            return None;
        }
        match self.on_remote(base) {
            Some((remote, branch)) => Some((Some(remote), branch)),
            None => (!base.starts_with(REMOTES)).then(|| (None, branch_name(base))),
        }
    }

    /// Where a new branch starts if somebody asks for `asked`. A branch of a remote comes before the local one.
    pub fn start(&self, asked: &str) -> Result<Start, BadStart> {
        let asked = asked.trim();
        let unknown = || BadStart::Unknown(asked.to_owned());
        if asked.is_empty() {
            return Err(BadStart::Empty);
        }
        // These mean another commit each time, so nobody could compare with them later.
        let moves = asked == "HEAD" || asked.ends_with("/HEAD");
        if moves || asked.contains("..") || asked.contains("@{") {
            return Err(unknown());
        }
        if asked.starts_with(TAGS) {
            return Ok(Start::Tag(asked.to_owned()));
        }
        let known = |name: String| self.known.contains(&name).then_some(name);
        if asked.starts_with("refs/") {
            let is_branch = asked.starts_with(HEADS) || asked.starts_with(REMOTES);
            let found = known(asked.to_owned()).filter(|_| is_branch);
            return found.map(Start::Branch).ok_or_else(unknown);
        }
        let mut remotes = self.remotes.iter();
        let is_full = remotes.any(|remote| asked.starts_with(&format!("{remote}/")));
        let full = known(format!("{REMOTES}{asked}")).filter(|_| is_full);
        let found = full
            .or_else(|| self.twin(asked).map(str::to_owned))
            .or_else(|| self.remote(asked))
            .or_else(|| known(format!("{HEADS}{asked}")));
        Ok(found.map_or_else(|| Start::Other(asked.to_owned()), Start::Branch))
    }

    /// Whether there is something with this full name.
    pub fn has(&self, reference: &str) -> bool {
        self.known.contains(reference)
    }

    pub fn has_local(&self, branch: &str) -> bool {
        self.known.contains(&format!("{HEADS}{branch}"))
    }

    pub fn locals(&self) -> BTreeSet<&str> {
        let names = self.known.iter();
        names.filter_map(|name| name.strip_prefix(HEADS)).collect()
    }

    /// The branch of this name on the only remote that has one.
    pub fn on_only_remote(&self, branch: &str) -> Option<String> {
        let remotes = self.remotes.iter();
        let remotes = remotes.filter(|remote| !remote.starts_with(OF_PULL_REQUESTS));
        let names = remotes.map(|remote| format!("{REMOTES}{remote}/{branch}"));
        let mut found = names.filter(|name| self.known.contains(name));
        found.next().filter(|_| found.next().is_none())
    }

    /// What commits are compared with if somebody names `branch`. `None` if no branch has that name.
    pub fn compared(&self, name: &str) -> Option<Compared> {
        // With `origin/` in front, it is not about the local branch.
        let branch = branch_name(name);
        let twin = self.twin(branch).filter(|_| branch == name);
        let known = |reference: String, name: String| {
            let is_known = self.known.contains(&reference);
            is_known.then_some(Named { reference, name })
        };
        let itself = |reference: String| {
            Compared::With(Named {
                name: reference.clone(),
                reference,
            })
        };
        let of_origin = format!("{REMOTES}origin/{branch}");
        if let Some(twin) = twin.filter(|twin| *twin != of_origin) {
            return Some(itself(twin.to_owned()));
        }
        let local = known(format!("{HEADS}{branch}"), branch.to_owned());
        let origin = known(of_origin, format!("origin/{branch}"));
        match (local, origin) {
            (Some(local), Some(origin)) => Some(Compared::Newest { local, origin }),
            (Some(only), None) | (None, Some(only)) => Some(Compared::With(only)),
            (None, None) => {
                let mut remotes = self.remotes.iter();
                let is_full = remotes.any(|remote| name.starts_with(&format!("{remote}/")));
                let full = format!("{REMOTES}{name}");
                match is_full && self.known.contains(&full) {
                    true => Some(itself(full)),
                    false => self.remote(name).map(itself),
                }
            }
        }
    }

    fn main_if_none_kept(&self) -> Option<Base> {
        match self.kept {
            Some(_) => None,
            None => self.base(None),
        }
    }

    /// What the changes of a checkout are counted from. Without a name it is its base. `None` if there
    /// is none.
    pub fn compared_from(&self, named: Option<&str>) -> Result<Option<From>, OtherBase> {
        let named = self.asked(named)?;
        if named == Some("") {
            return Ok(None);
        }
        let main = self.main_if_none_kept();
        let is_main = |main: &Base| named.is_none_or(|named| named == main.branch);
        let name = match (main.filter(is_main), named) {
            (Some(main), _) => main.reference,
            (None, Some(named)) => named.to_owned(),
            (None, None) => return Ok(None),
        };
        Ok(Some(self.find(name)))
    }

    fn find(&self, name: String) -> From {
        if is_commit(&name) {
            return From::Commit(name);
        }
        let known = |name: String| self.known.contains(&name).then_some(name);
        if name.starts_with("refs/") {
            let is_branch = name.starts_with(HEADS) || name.starts_with(REMOTES);
            let found = known(name.clone()).filter(|_| is_branch);
            return found.map_or(From::Missing(name), From::Branch);
        }
        let trimmed = name.trim();
        let short = branch_name(trimmed);
        let twin = self.twin(short).filter(|_| short == trimmed);
        let is_full = |remote: &String| trimmed.starts_with(&format!("{remote}/"));
        let full = || {
            let full = known(format!("{REMOTES}{trimmed}"));
            full.filter(|_| self.remotes.iter().any(is_full))
        };
        let found = twin.map(str::to_owned);
        let found = found.or_else(|| known(format!("{REMOTES}origin/{short}")));
        let found = found.or_else(|| known(format!("{HEADS}{short}")));
        let found = found.or_else(full).or_else(|| self.remote(trimmed));
        found.map_or(From::Commit(name), From::Branch)
    }

    fn main_branch(&self, current: Option<&str>) -> Option<String> {
        if let Some(main) = self.main.get("origin") {
            let twin = main
                .strip_prefix("refs/remotes/origin/")
                .and_then(|branch| self.twin(branch));
            return Some(twin.unwrap_or(main).to_owned());
        }
        if let Some(main) = self.main_of_other_remotes(current) {
            return Some(main.to_owned());
        }
        let usual = USUAL.iter().find_map(|branch| {
            let twin = self.twin(branch).map(str::to_owned);
            twin.or_else(|| self.remote(branch))
        });
        if usual.is_some() {
            return usual;
        }
        let branch = self.main_local(current)?;
        let twin = self.twin(branch).map(str::to_owned);
        Some(twin.unwrap_or_else(|| format!("{HEADS}{branch}")))
    }

    fn main_of_other_remotes(&self, current: Option<&str>) -> Option<&str> {
        if self.main.len() > 1 {
            // The remote that the user's own main branch follows, if that is only one.
            let twins = USUAL.into_iter().chain(current);
            let twins = twins.filter_map(|branch| self.twin(branch));
            let followed: BTreeSet<&str> = twins
                .filter_map(|twin| {
                    let mut mains = self.main.iter();
                    mains.find(|(remote, _)| twin.starts_with(&format!("{REMOTES}{remote}/")))
                })
                .map(|(_, main)| main.as_str())
                .collect();
            if let (1, Some(main)) = (followed.len(), followed.first()) {
                return Some(main);
            }
            if let Some(main) = self.main.get("upstream") {
                return Some(main);
            }
        }
        self.main.values().next().map(String::as_str)
    }

    fn main_local<'a>(&'a self, current: Option<&'a str>) -> Option<&'a str> {
        let is_known = |branch: &&str| self.known.contains(&format!("{HEADS}{branch}"));
        if let Some(usual) = USUAL.into_iter().find(is_known) {
            return Some(usual);
        }
        let mut local = self
            .known
            .iter()
            .filter_map(|name| name.strip_prefix(HEADS));
        match (local.next(), local.next()) {
            (Some(only), None) => Some(only),
            _ => current.filter(is_known),
        }
    }

    fn twin(&self, branch: &str) -> Option<&str> {
        let twin = self.twins.get(&format!("{HEADS}{branch}"))?;
        let is_there = twin.starts_with(REMOTES) && self.known.contains(twin);
        is_there.then_some(twin)
    }

    /// The branch of this name on `origin`, or on the only other remote that has it.
    fn remote(&self, branch: &str) -> Option<String> {
        let on = |remote: &str| {
            let name = format!("{REMOTES}{remote}/{branch}");
            self.known.contains(&name).then_some(name)
        };
        on("origin").or_else(|| {
            let remotes = self.remotes.iter();
            let mut found = remotes
                .filter(|remote| !remote.starts_with(OF_PULL_REQUESTS))
                .filter_map(|remote| on(remote));
            found.next().filter(|_| found.next().is_none())
        })
    }

    /// The remote and the branch in a full name.
    pub fn on_remote<'a>(&self, reference: &'a str) -> Option<(&str, &'a str)> {
        let name = reference.strip_prefix(REMOTES)?;
        self.remotes.iter().find_map(|remote| {
            let branch = name.strip_prefix(remote.as_str())?.strip_prefix('/')?;
            Some((remote.as_str(), branch))
        })
    }
}

impl Base {
    /// The branch that this stands for in a checkout with `current` checked out. Only the name
    /// counts, whichever remote the base was found on.
    pub fn branch(&self, current: Option<&str>) -> BaseBranch {
        BaseBranch {
            remote: None,
            branch: self.branch.clone(),
            is_current: current == Some(self.branch.as_str()),
        }
    }

    pub fn is_apart_from(&self, current: &str) -> bool {
        is_apart(&self.branch, current)
    }
}

/// Whether to count how far `current` is from a base. The branch with just that name is not counted.
pub fn is_apart(base: &str, current: &str) -> bool {
    let name = branch_name(base);
    let is_full = base.starts_with(HEADS) || base.starts_with(REMOTES);
    !name.is_empty() && (is_full || name != current)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Lines of a name, what it stands for, and what it follows. A branch stands for the
    /// one it follows if both have the same name.
    fn refs(lines: &[(&str, &str, &str)], remotes: &str) -> Refs {
        let line = |(name, stands_for, follows): &(&str, &str, &str)| {
            let there = match follows.rsplit('/').next() == name.rsplit('/').next() {
                true => name,
                false => "refs/heads/other",
            };
            format!("{name}\0{stands_for}\0{follows}\0{there}\012ab\0ahead 1")
        };
        let lines: Vec<String> = lines.iter().map(line).collect();
        Refs::read(&lines.join("\n"), remotes)
    }

    fn base(refs: &Refs, current: Option<&str>) -> String {
        refs.base(current)
            .map_or("none".into(), |base| base.reference)
    }

    #[test]
    fn origin_says_which_branch_is_the_main_one() {
        let origin = [
            ("refs/heads/a", "", ""),
            ("refs/remotes/origin/HEAD", "refs/remotes/origin/next", ""),
            ("refs/remotes/origin/main", "", ""),
            ("refs/remotes/origin/next", "", ""),
        ];
        let found = refs(&origin, "origin").base(Some("a")).unwrap();
        assert_eq!(found.reference, "refs/remotes/origin/next");
        assert_eq!(found.branch, "next");
        assert!(found.is_apart_from("a"));
        assert!(!found.is_apart_from("next"));
        assert!(found.branch(Some("next")).is_current);
    }

    #[test]
    fn a_fork_is_compared_with_what_its_own_branch_follows() {
        let fork = [
            ("refs/heads/main", "", "refs/remotes/upstream/main"),
            ("refs/remotes/origin/HEAD", "refs/remotes/origin/main", ""),
            ("refs/remotes/origin/main", "", ""),
            ("refs/remotes/upstream/main", "", ""),
        ];
        let refs = refs(&fork, "origin\nupstream");
        assert_eq!(base(&refs, None), "refs/remotes/upstream/main");
    }

    #[test]
    fn without_origin_other_remotes_say_it() {
        let two = [
            ("refs/heads/work", "", "refs/remotes/b/work"),
            ("refs/remotes/a/HEAD", "refs/remotes/a/main", ""),
            ("refs/remotes/a/main", "", ""),
            ("refs/remotes/b/HEAD", "refs/remotes/b/main", ""),
            ("refs/remotes/b/main", "", ""),
            ("refs/remotes/b/work", "", ""),
        ];
        let known = refs(&two, "a\nb");
        assert_eq!(base(&known, Some("work")), "refs/remotes/b/main");
        assert_eq!(base(&known, None), "refs/remotes/a/main");
        let one = refs(&two[..3], "a");
        assert_eq!(base(&one, None), "refs/remotes/a/main");
    }

    #[test]
    fn a_usual_name_is_the_next_best_guess() {
        let remote = [
            ("refs/heads/a", "", ""),
            ("refs/remotes/team/company/master", "", ""),
        ];
        let known = refs(&remote, "team\nteam/company");
        let found = known.base(Some("a")).unwrap();
        assert_eq!(found.reference, "refs/remotes/team/company/master");
        assert_eq!(found.branch, "master");
        let local = [("refs/heads/a", "", ""), ("refs/heads/trunk", "", "")];
        assert_eq!(base(&refs(&local, ""), Some("a")), "refs/heads/trunk");
        let of_pull_request = [("refs/remotes/paseo-pr-1/main", "", "")];
        assert_eq!(base(&refs(&of_pull_request, "paseo-pr-1"), None), "none");
    }

    #[test]
    fn otherwise_it_is_the_only_branch_or_the_current_one() {
        let two = [("refs/heads/a", "", ""), ("refs/heads/b", "", "")];
        assert_eq!(base(&refs(&two[..1], ""), None), "refs/heads/a");
        assert_eq!(base(&refs(&two, ""), Some("b")), "refs/heads/b");
        assert_eq!(base(&refs(&two, ""), None), "none");
        assert_eq!(base(&refs(&[], ""), Some("b")), "none");
    }

    #[test]
    fn commits_are_compared_with_the_branch_that_is_meant() {
        let with = |reference: &str, name: &str| {
            Some(Compared::With(Named {
                reference: reference.into(),
                name: name.into(),
            }))
        };
        let lines = [
            ("refs/heads/both", "", "refs/remotes/origin/both"),
            ("refs/remotes/origin/both", "", ""),
            ("refs/heads/local", "", ""),
            ("refs/remotes/origin/there", "", ""),
            ("refs/heads/fork", "", "refs/remotes/up/fork"),
            ("refs/remotes/up/fork", "", ""),
            ("refs/remotes/origin/fork", "", ""),
            ("refs/remotes/up/only", "", ""),
        ];
        let refs = refs(&lines, "origin\nup");
        assert!(matches!(
            refs.compared("both"),
            Some(Compared::Newest { .. })
        ));
        assert_eq!(refs.compared("local"), with("refs/heads/local", "local"));
        let there = with("refs/remotes/origin/there", "origin/there");
        assert_eq!(refs.compared("there"), there);
        let fork = "refs/remotes/up/fork";
        assert_eq!(refs.compared("fork"), with(fork, fork));
        assert_eq!(refs.compared("up/fork"), with(fork, fork));
        let only = "refs/remotes/up/only";
        assert_eq!(refs.compared("only"), with(only, only));
        assert_eq!(refs.compared("nowhere"), None);
    }

    #[test]
    fn an_update_comes_from_the_newer_copy_of_a_branch() {
        let lines = [
            ("refs/heads/main", "", ""),
            ("refs/remotes/origin/main", "", ""),
            ("refs/heads/local", "", ""),
            ("refs/remotes/up/only", "", ""),
        ];
        let refs = refs(&lines, "origin\nup");
        let shown = |named| match refs.update_from(named).unwrap() {
            Some(Update::Branch(Compared::With(one))) => one.name,
            Some(Update::Branch(Compared::Newest { local, origin })) => {
                format!("{} or {}", local.name, origin.name)
            }
            other => format!("{other:?}"),
        };
        for named in [None, Some("main"), Some("origin/main")] {
            assert_eq!(shown(named), "main or origin/main");
        }
        assert_eq!(shown(Some("refs/heads/main")), "refs/heads/main");
        assert_eq!(shown(Some("local")), "local");
        assert_eq!(shown(Some("up/only")), "refs/remotes/up/only");
        assert_eq!(shown(Some("v1")), "Some(Commit(\"v1\"))");
        let gone = "refs/heads/gone";
        assert_eq!(
            refs.update_from(Some(gone)),
            Ok(Some(Update::Missing(gone.into())))
        );
        assert_eq!(Refs::default().update_from(None), Ok(None));
    }

    #[test]
    fn only_own_branches_get_the_commits_of_others() {
        let refs = refs(&[], "origin\nup");
        let targets = [
            ("main", Some("main")),
            ("refs/heads/a/b", Some("a/b")),
            ("refs/remotes/origin/a/b", Some("a/b")),
            ("refs/remotes/up/main", None),
            ("refs/tags/v1", None),
        ];
        for (base, target) in targets {
            assert_eq!(refs.target(base), target, "{base}");
        }
    }

    #[test]
    fn changes_are_counted_from_the_branch_that_is_meant() {
        let lines = [
            ("refs/heads/main", "", "refs/remotes/up/main"),
            ("refs/remotes/up/main", "", ""),
            ("refs/remotes/origin/main", "", ""),
            ("refs/heads/both", "", ""),
            ("refs/remotes/origin/both", "", ""),
            ("refs/heads/local", "", ""),
            ("refs/remotes/up/only", "", ""),
        ];
        let refs = refs(&lines, "origin\nup");
        let branch = |named| match refs.compared_from(named).unwrap() {
            Some(From::Branch(name)) => name,
            other => format!("{other:?}"),
        };
        assert_eq!(branch(None), "refs/remotes/up/main");
        assert_eq!(branch(Some("main")), "refs/remotes/up/main");
        assert_eq!(branch(Some("origin/main")), "refs/remotes/origin/main");
        assert_eq!(branch(Some("both")), "refs/remotes/origin/both");
        assert_eq!(branch(Some("refs/heads/both")), "refs/heads/both");
        assert_eq!(branch(Some("local")), "refs/heads/local");
        assert_eq!(branch(Some("up/only")), "refs/remotes/up/only");
        assert_eq!(branch(Some("only")), "refs/remotes/up/only");
        let commit = |name: &str| Some(From::Commit(name.into()));
        assert_eq!(refs.compared_from(Some("v1")), Ok(commit("v1")));
        assert_eq!(
            refs.compared_from(Some("refs/tags/v1")),
            Ok(commit("refs/tags/v1"))
        );
        let missing = Some(From::Missing("refs/heads/gone".into()));
        assert_eq!(refs.compared_from(Some("refs/heads/gone")), Ok(missing));
        assert_eq!(Refs::default().compared_from(None), Ok(None));
    }

    #[test]
    fn knows_what_a_branch_follows() {
        let known = refs(&[("refs/heads/a", "", "refs/remotes/o/b")], "o");
        let tracking = known.tracking("a");
        assert_eq!(tracking.reference, "refs/remotes/o/b");
        assert_eq!(tracking.distance, "ahead 1");
        assert_eq!(known.tracking("b"), Tracking::default());
    }
    #[test]
    fn a_new_branch_starts_at_the_branch_of_a_remote_first() {
        let all = [
            ("refs/heads/main", "", "refs/remotes/up/main"),
            ("refs/heads/own", "", ""),
            ("refs/heads/both", "", ""),
            ("refs/remotes/origin/both", "", ""),
            ("refs/remotes/up/both", "", ""),
            ("refs/remotes/up/main", "", ""),
        ];
        let refs = refs(&all, "origin\nup");
        let branch = |name: &str| Ok(Start::Branch(name.into()));
        let unknown = |name: &str| Err(BadStart::Unknown(name.into()));
        let cases = [
            (" main ", branch("refs/remotes/up/main")),
            ("both", branch("refs/remotes/origin/both")),
            ("up/both", branch("refs/remotes/up/both")),
            ("own", branch("refs/heads/own")),
            ("refs/heads/main", branch("refs/heads/main")),
            ("v1", Ok(Start::Other("v1".into()))),
            ("refs/tags/v1", Ok(Start::Tag("refs/tags/v1".into()))),
            ("refs/heads/gone", unknown("refs/heads/gone")),
            ("refs/notes/x", unknown("refs/notes/x")),
            ("HEAD", unknown("HEAD")),
            ("main..own", unknown("main..own")),
            ("  ", Err(BadStart::Empty)),
        ];
        for (asked, start) in cases {
            assert_eq!(refs.start(asked), start, "{asked}");
        }
        assert_eq!(refs.on_only_remote("both"), None);
        assert_eq!(
            refs.on_only_remote("main").as_deref(),
            Some("refs/remotes/up/main")
        );
        assert_eq!(refs.on_remote("refs/remotes/up/both"), Some(("up", "both")));
    }

    #[test]
    fn a_base_that_was_written_down_is_the_only_one() {
        let known = [
            ("refs/heads/main", "", "refs/remotes/up/main"),
            ("refs/heads/side", "", ""),
            ("refs/remotes/origin/main", "", ""),
            ("refs/remotes/up/main", "", ""),
        ];
        let kept = |base: &str| refs(&known, "origin\nup").with_kept(Some(base.into()));
        let up = kept("refs/remotes/up/main");
        let there = || From::Branch("refs/remotes/up/main".into());
        for asked in [None, Some(""), Some("main"), Some("refs/remotes/up/main")] {
            assert_eq!(up.compared_from(asked), Ok(Some(there())));
        }
        let error = up.compared_from(Some("refs/remotes/origin/main"));
        assert_eq!(
            error.unwrap_err().to_string(),
            "Base ref mismatch: stored refs/remotes/up/main, requested refs/remotes/origin/main"
        );
        let basis = up.basis(Some("main")).unwrap();
        assert_eq!(
            (basis.name.as_str(), basis.from),
            ("refs/remotes/up/main", there())
        );
        let branch = basis.branch.unwrap();
        assert_eq!(
            (branch.remote.as_deref(), branch.is_current),
            (Some("up"), true)
        );
        assert!(is_apart(&basis.name, "main"));

        let local = kept("refs/heads/side").basis(Some("side")).unwrap();
        assert!(local.branch.unwrap().is_current);
        let gone = kept("refs/remotes/old/main").basis(None).unwrap();
        assert_eq!(gone.branch, None);
        assert_eq!(gone.from, From::Missing("refs/remotes/old/main".into()));
        assert_eq!(kept("refs/tags/v1").basis(None).unwrap().branch, None);
    }
}
