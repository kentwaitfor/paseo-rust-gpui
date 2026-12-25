//! Which folders of workspaces the daemon watches, and which it reads only once.

use std::collections::BTreeSet;

/// A workspace that a client shows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Shown<'a> {
    pub id: &'a str,
    pub folder: &'a str,
    /// Hidden from lists unless a client asks for it.
    pub background: bool,
    /// A client looks at it, or did something there a moment ago.
    pub looked_at: bool,
    /// An agent works there right now.
    pub is_working: bool,
    /// How much it needs the user, the smallest first. `None` if it does not.
    pub urgency: Option<u8>,
    pub pinned: bool,
    /// When something last happened there.
    pub active_at: &'a str,
    /// Its repository was read since the daemon started, and its code host was asked.
    pub is_read: bool,
    /// Its branch has an open pull request.
    pub has_pull_request: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Plan {
    /// Folders to read again after every change.
    pub watch: BTreeSet<String>,
    /// Folders to read once, in this order.
    pub read: Vec<String>,
    /// Folders that are not watched, but whose pull request is.
    pub ask: BTreeSet<String>,
}

impl Plan {
    /// Watching costs a lot in large folders, so it is only for where something happens.
    pub fn new<'a>(shown: impl IntoIterator<Item = Shown<'a>>) -> Self {
        let mut watch = BTreeSet::new();
        let mut ask = BTreeSet::new();
        let mut others = vec![];
        for one in shown {
            if one.looked_at || (one.is_working && !one.background) {
                watch.insert(one.folder.to_owned());
                continue;
            }
            if one.background {
                continue;
            }
            if one.has_pull_request {
                ask.insert(one.folder.to_owned());
            }
            if !one.is_read {
                others.push(one);
            }
        }
        ask.retain(|folder| !watch.contains(folder));
        others.sort_by(|a, b| {
            let first = |one: &Shown| (one.urgency.is_none(), one.urgency, !one.pinned);
            let newest = b.active_at.cmp(a.active_at);
            first(a).cmp(&first(b)).then(newest).then(a.id.cmp(b.id))
        });
        let mut read: Vec<String> = vec![];
        for one in others {
            if !watch.contains(one.folder) && !read.iter().any(|folder| folder == one.folder) {
                read.push(one.folder.to_owned());
            }
        }
        Self { watch, read, ask }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn shown<'a>(id: &'a str, folder: &'a str) -> Shown<'a> {
        Shown {
            id,
            folder,
            background: false,
            looked_at: false,
            is_working: false,
            urgency: None,
            pinned: false,
            active_at: "",
            is_read: false,
            has_pull_request: false,
        }
    }

    #[test]
    fn only_folders_where_something_happens_are_watched() {
        let plan = Plan::new([
            Shown {
                looked_at: true,
                background: true,
                is_read: true,
                has_pull_request: true,
                ..shown("1", "/looked-at")
            },
            shown("2", "/looked-at"),
            Shown {
                is_working: true,
                ..shown("3", "/works")
            },
            Shown {
                is_working: true,
                background: true,
                ..shown("4", "/hidden")
            },
            Shown {
                is_read: true,
                has_pull_request: true,
                ..shown("5", "/read")
            },
            shown("6", "/new"),
            shown("7", "/new"),
        ]);
        let watch = ["/looked-at", "/works"].map(str::to_owned);
        assert_eq!(plan.watch, BTreeSet::from(watch));
        assert_eq!(plan.read, ["/new"]);
        assert_eq!(plan.ask, BTreeSet::from(["/read".to_owned()]));
    }

    #[test]
    fn what_the_user_sees_first_is_read_first() {
        let at = |id, active_at| Shown {
            active_at,
            ..shown(id, id)
        };
        let plan = Plan::new([
            at("old", "1"),
            at("same", "2"),
            at("new", "2"),
            Shown {
                pinned: true,
                ..at("pinned", "0")
            },
            Shown {
                urgency: Some(4),
                ..at("finished", "0")
            },
            Shown {
                urgency: Some(0),
                ..at("asks", "0")
            },
        ]);
        let order = ["asks", "finished", "pinned", "new", "same", "old"];
        assert_eq!(plan.read, order);
    }
}
