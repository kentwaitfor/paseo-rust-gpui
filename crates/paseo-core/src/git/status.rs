use super::{Config, Distance, REMOTES};

/// What `git status --porcelain=v2 --branch` says.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Status {
    /// `None` before the first commit.
    pub commit: Option<String>,
    /// `None` before the first commit, and when no branch is checked out.
    pub branch: Option<String>,
    pub dirty: bool,
    follows: Option<Follows>,
}

/// The branch that this one follows, by its short name.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Follows {
    name: String,
    distance: Compared,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Compared {
    Gone,
    /// The branch is there, but Git was told not to count.
    NotCounted,
    Counted(Distance),
}

/// What `git for-each-ref` says about the branch that another one follows. Both are empty if Git
/// finds none.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Tracking {
    pub reference: String,
    /// Such as `ahead 1, behind 2`, or `gone`.
    pub distance: String,
}

/// How a branch stands to the one it follows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Upstream {
    Tracked {
        reference: String,
        distance: Distance,
    },
    /// It follows a branch that was there and is not any more.
    Gone,
    /// It follows none, so it was never pushed.
    None,
    /// It follows one that this copy of the repository has no record of.
    Unknown,
}

impl Status {
    /// `None` if this is not what Git prints.
    pub fn read(printed: &str) -> Option<Self> {
        let (mut commit, mut head, mut follows) = (None, None, None);
        let (mut distance, mut dirty) = (Compared::Gone, false);
        for line in printed.lines() {
            if let Some(id) = line.strip_prefix("# branch.oid ") {
                commit = Some(id.trim());
            } else if let Some(name) = line.strip_prefix("# branch.head ") {
                head = Some(name.trim());
            } else if let Some(name) = line.strip_prefix("# branch.upstream ") {
                follows = Some(name.trim()).filter(|name| !name.is_empty());
            } else if let Some(counts) = line.strip_prefix("# branch.ab ") {
                distance = counted(counts).map_or(Compared::NotCounted, Compared::Counted);
            } else if ["1 ", "2 ", "u ", "? "]
                .iter()
                .any(|kind| line.starts_with(kind))
            {
                dirty = true;
            }
        }
        let commit = Some(commit?).filter(|id| !id.is_empty() && *id != "(initial)");
        let head = Some(head?).filter(|name| !name.is_empty() && *name != "(detached)");
        Some(Self {
            commit: commit.map(str::to_owned),
            branch: head.filter(|_| commit.is_some()).map(str::to_owned),
            dirty,
            follows: follows.map(|name| Follows {
                name: name.to_owned(),
                distance,
            }),
        })
    }

    /// How `branch` stands to the one it follows. `branch` is not the one of this status while
    /// commits are being moved, because Git then says that none is checked out.
    pub fn upstream(&self, branch: &str, config: &Config, tracking: &Tracking) -> Upstream {
        let remote = config.of_branch(branch, "remote");
        let merge = config.of_branch(branch, "merge");
        let unnamed = match remote.is_some() && merge.is_some() {
            true => Upstream::Unknown,
            false => Upstream::None,
        };
        if self.branch.is_none() {
            return tracking.upstream(unnamed);
        }
        let Some(follows) = &self.follows else {
            return unnamed;
        };
        match follows.distance {
            Compared::Gone => Upstream::Gone,
            Compared::NotCounted => tracking.upstream(unnamed),
            Compared::Counted(distance) => Upstream::Tracked {
                reference: match (remote, merge) {
                    _ if !tracking.reference.is_empty() => tracking.reference.clone(),
                    (Some("."), Some(merge)) => merge.to_owned(),
                    _ => format!("{REMOTES}{}", follows.name),
                },
                distance,
            },
        }
    }
}

impl Tracking {
    fn upstream(&self, unnamed: Upstream) -> Upstream {
        if self.reference.is_empty() {
            return unnamed;
        }
        if self.distance == "gone" {
            return Upstream::Gone;
        }
        let count = |word: &str| {
            let mut words = self.distance.split([' ', ',']);
            words.find(|other| *other == word)?;
            words.next()?.parse().ok()
        };
        Upstream::Tracked {
            reference: self.reference.clone(),
            distance: Distance {
                ahead: count("ahead").unwrap_or(0),
                behind: count("behind").unwrap_or(0),
            },
        }
    }
}

/// `+1 -2`. Git writes `+? -?` if it did not count.
fn counted(counts: &str) -> Option<Distance> {
    let (ahead, behind) = counts.trim().split_once(' ')?;
    Some(Distance {
        ahead: ahead.strip_prefix('+')?.parse().ok()?,
        behind: behind.strip_prefix('-')?.parse().ok()?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tracking(reference: &str, distance: &str) -> Tracking {
        Tracking {
            reference: reference.into(),
            distance: distance.into(),
        }
    }

    fn tracked(reference: &str, ahead: u32, behind: u32) -> Upstream {
        Upstream::Tracked {
            reference: reference.into(),
            distance: Distance { ahead, behind },
        }
    }

    #[test]
    fn reads_the_branch_and_whether_files_changed() {
        let read = |text| Status::read(text).unwrap();
        let clean = read("# branch.oid 1dd8\n# branch.head main\n");
        assert_eq!(clean.commit.as_deref(), Some("1dd8"));
        assert_eq!(
            (clean.branch.as_deref(), clean.dirty),
            (Some("main"), false)
        );
        assert!(read("# branch.oid 1dd8\n# branch.head main\n? new.txt").dirty);
        assert!(!read("# branch.oid 1dd8\n# branch.head main\n! left-out.txt").dirty);
        let detached = read("# branch.oid 1dd8\n# branch.head (detached)");
        assert_eq!((detached.commit.is_some(), detached.branch), (true, None));
        let new = read("# branch.oid (initial)\n# branch.head main");
        assert_eq!((new.commit, new.branch), (None, None));
        assert_eq!(Status::read("fatal"), None);
    }

    #[test]
    fn says_how_a_branch_stands_to_the_one_it_follows() {
        let config = Config::read("branch.a.remote\norigin\0branch.a.merge\nrefs/heads/a\0");
        let status =
            |rest: &str| Status::read(&format!("# branch.oid 1\n# branch.head a\n{rest}")).unwrap();
        let none = Tracking::default();
        let upstream =
            |rest: &str, tracking: &Tracking| status(rest).upstream("a", &config, tracking);
        let follows = "# branch.upstream origin/a\n";
        let counted = format!("{follows}# branch.ab +2 -1");
        assert_eq!(
            upstream(&counted, &none),
            tracked("refs/remotes/origin/a", 2, 1)
        );
        assert_eq!(upstream(follows, &none), Upstream::Gone);
        assert_eq!(upstream("", &none), Upstream::Unknown);
        assert_eq!(
            status("").upstream("a", &Config::default(), &none),
            Upstream::None
        );
        let unsure = format!("{follows}# branch.ab +? -?");
        let known = tracking("refs/remotes/origin/a", "behind 3");
        assert_eq!(
            upstream(&unsure, &known),
            tracked("refs/remotes/origin/a", 0, 3)
        );
    }

    #[test]
    fn a_branch_whose_commits_are_moved_still_has_an_upstream() {
        let moving = Status::read("# branch.oid 1\n# branch.head (detached)").unwrap();
        let config = Config::default();
        let known = tracking("refs/remotes/origin/a", "ahead 1, behind 2");
        let upstream = |tracking: &Tracking| moving.upstream("a", &config, tracking);
        assert_eq!(upstream(&known), tracked("refs/remotes/origin/a", 1, 2));
        assert_eq!(
            upstream(&tracking("refs/remotes/origin/a", "gone")),
            Upstream::Gone
        );
        assert_eq!(upstream(&Tracking::default()), Upstream::None);
    }

    #[test]
    fn a_branch_can_follow_a_local_one() {
        let config = Config::read("branch.a.remote\n.\0branch.a.merge\nrefs/heads/main\0");
        let status = Status::read(
            "# branch.oid 1\n# branch.head a\n# branch.upstream main\n# branch.ab +1 -0",
        )
        .unwrap();
        let upstream = status.upstream("a", &config, &Tracking::default());
        assert_eq!(upstream, tracked("refs/heads/main", 1, 0));
    }
}
