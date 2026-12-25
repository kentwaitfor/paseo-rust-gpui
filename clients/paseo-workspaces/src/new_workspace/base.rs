//! What a new worktree starts from: a branch or a change request.

use paseo_client::chat::Time;
use paseo_client::checkouts::Git;
use paseo_client::references::Found;
use paseo_protocol::{
    BranchSuggestionsResponsePayloadBranchDetailsItem as Detail, ChangeRequestCheckoutSource,
    WorkspaceCreateRequestSourceWorktreeAction as WireAction,
};

const REMOTES: &str = "refs/remotes/";
const HEADS: &str = "refs/heads/";

/// What a new worktree does with what the user picked.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Action {
    /// Starts a new branch from it.
    BranchOff,
    /// Works on it.
    CheckOut,
}

impl From<Action> for WireAction {
    fn from(action: Action) -> Self {
        match action {
            Action::BranchOff => Self::BranchOff,
            Action::CheckOut => Self::Checkout,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Kind {
    Branch,
    /// A pull request, or a merge request on GitLab.
    Change,
}

impl Kind {
    pub const fn usual_action(self) -> Action {
        match self {
            Self::Branch => Action::BranchOff,
            Self::Change => Action::CheckOut,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Branch {
    /// As people read it.
    pub name: String,
    /// The exact one, such as `refs/heads/main`.
    pub reference: String,
    /// What a screen reader says.
    pub spoken: String,
    /// How far the local one is from the remote one, such as "+1 −2".
    pub distance: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Base {
    Branch(Branch),
    Change(Box<Found>),
}

/// Tells the bases of a repository apart.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub enum BaseId {
    Branch(String),
    Change(i64),
}

impl Base {
    pub const fn kind(&self) -> Kind {
        match self {
            Self::Branch(_) => Kind::Branch,
            Self::Change(_) => Kind::Change,
        }
    }

    pub fn id(&self) -> BaseId {
        match self {
            Self::Branch(branch) => BaseId::Branch(branch.reference.clone()),
            Self::Change(change) => BaseId::Change(change.number),
        }
    }

    pub fn label(&self) -> String {
        match self {
            Self::Branch(branch) => branch.name.clone(),
            Self::Change(change) => format!("{} {}", number_of(change), change.title),
        }
    }

    fn named(reference: &str, what: &str) -> Self {
        let name = branch_name(reference);
        Self::Branch(Branch {
            name: name.into(),
            reference: reference.into(),
            spoken: format!("{name}, {what}"),
            distance: None,
        })
    }
}

/// As the host of the repository writes it.
pub fn number_of(change: &Found) -> String {
    let is_gitlab = change.forge.as_deref() == Some("gitlab");
    let sign = if is_gitlab { '!' } else { '#' };
    format!("{sign}{}", change.number)
}

/// How a reference reads. Requests have the exact one.
pub fn branch_name(reference: &str) -> &str {
    if let Some(name) = reference.strip_prefix(HEADS) {
        return name;
    }
    let Some(rest) = reference.strip_prefix(REMOTES) else {
        return reference;
    };
    rest.split_once('/').map_or(rest, |(_, name)| name)
}

/// Where it lives.
fn place(reference: &str) -> Option<&str> {
    if reference.starts_with(HEADS) {
        return Some("local");
    }
    let rest = reference.strip_prefix(REMOTES)?;
    Some(rest.split_once('/')?.0)
}

/// What the user gets who picks nothing. A fork goes on with the branch of its agent, also with
/// commits that are nowhere else. All others start where the daemon would.
pub fn usual_base(git: &Git, is_fork: bool) -> Option<Base> {
    let told = |told: &Option<Option<String>>| {
        let text = told.clone().flatten();
        text.filter(|text| !text.is_empty())
    };
    let branch = git.branch.as_deref().filter(|branch| !branch.is_empty());
    let local = || Some(Base::named(&format!("{HEADS}{}", branch?), "local branch"));
    if is_fork {
        return local();
    }
    if let Some(base) = told(&git.default_base) {
        return Some(Base::named(&base, "default branch"));
    }
    // Daemons before 0.19.2 don't tell the default one.
    branch?;
    let upstream = told(&git.upstream);
    upstream.map_or_else(local, |own| Some(Base::named(&own, "upstream branch")))
}

fn commits(count: i64) -> String {
    let word = if count == 1 { "commit" } else { "commits" };
    format!("{count} {word}")
}

fn distance(ahead: i64, behind: i64) -> Option<String> {
    let ahead = (ahead > 0).then(|| format!("+{ahead}"));
    let behind = (behind > 0).then(|| format!("−{behind}"));
    let parts: Vec<_> = ahead.into_iter().chain(behind).collect();
    (!parts.is_empty()).then(|| parts.join(" "))
}

fn spoken_distance(ahead: i64, behind: i64, name: &str) -> String {
    match (ahead, behind) {
        (0, 0) => format!("up to date with origin {name}"),
        (1.., 1..) => format!("{} ahead and {behind} behind origin {name}", commits(ahead)),
        (1.., _) => format!("{} ahead of origin {name}", commits(ahead)),
        _ => format!("{} behind origin {name}", commits(behind)),
    }
}

/// A branch has a row for each side only if the two differ, or if nobody knows.
fn rows_of(detail: &Detail) -> Vec<Branch> {
    let name = &detail.name;
    let branch = |name: String, reference: String, spoken: String| Branch {
        name,
        reference,
        spoken,
        distance: None,
    };
    if detail.has_local.is_none() && detail.has_remote.is_none() {
        let spoken = format!("{name}, branch");
        return vec![branch(name.clone(), name.clone(), spoken)];
    }
    let has_local = detail.has_local == Some(true);
    let has_remote = detail.has_remote == Some(true);
    let apart = detail.local_ahead.zip(detail.local_behind);
    let apart = apart.filter(|_| has_local && has_remote);
    let is_same = apart.is_some_and(|(ahead, behind)| ahead <= 0 && behind <= 0);
    let mut rows = vec![];
    if has_remote {
        let reference = format!("{REMOTES}origin/{name}");
        let spoken = format!("{name}, origin branch");
        rows.push(branch(name.clone(), reference, spoken));
    }
    if has_local && !(has_remote && is_same) {
        let shown = if has_remote {
            format!("{name} (local)")
        } else {
            name.clone()
        };
        let spoken = format!("{name}, local branch");
        let mut own = branch(shown, format!("{HEADS}{name}"), spoken);
        if let Some((ahead, behind)) = apart {
            own.distance = distance(ahead, behind);
            own.spoken = format!("{}, {}", own.spoken, spoken_distance(ahead, behind, name));
        }
        rows.push(own);
    }
    rows
}

/// All that a new worktree can start from, the latest first.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Bases {
    all: Vec<Base>,
    chosen: Option<BaseId>,
}

impl Bases {
    /// `chosen` comes first if it is not among the others.
    pub fn new(branches: &[Detail], changes: &[Found], chosen: Option<Base>) -> Self {
        let branches = branches.iter().flat_map(|detail| {
            let time = detail.committer_date.0;
            let rows = rows_of(detail).into_iter();
            rows.map(move |row| (time, Base::Branch(row)))
        });
        let changes = changes.iter().filter(|change| change.branch().is_some());
        let changes = changes.map(|change| {
            let seconds = |Time(at): Time| at.div_euclid(1000) as f64;
            let time = change.last_change().map_or(0., seconds);
            (time, Base::Change(Box::new(change.clone())))
        });
        let mut all: Vec<_> = branches.chain(changes).collect();
        let id = chosen.as_ref().map(Base::id);
        if let Some(mut base) = chosen
            && !all.iter().any(|(_, known)| known.id() == base.id())
        {
            tell_apart(&mut base, &all);
            all.push((f64::INFINITY, base));
        }
        all.sort_by(|(a, _), (b, _)| b.total_cmp(a));
        Self {
            all: all.into_iter().map(|(_, base)| base).collect(),
            chosen: id,
        }
    }

    pub fn chosen(&self) -> Option<&Base> {
        self.all.iter().find(|base| Some(base.id()) == self.chosen)
    }

    pub fn get(&self, id: &BaseId) -> Option<&Base> {
        self.all.iter().find(|base| base.id() == *id)
    }

    /// The rows of one of the two lists. Working on a branch is always about the local one, so both
    /// sides of a branch are a single row then.
    pub fn list(&self, kind: Kind, action: Action) -> Vec<(BaseId, String)> {
        let own = self.all.iter().filter(|base| base.kind() == kind);
        if kind == Kind::Change || action == Action::BranchOff {
            return own.map(|base| (base.id(), base.label())).collect();
        }
        let mut rows: Vec<(BaseId, String)> = vec![];
        for base in own {
            let Base::Branch(branch) = base else { continue };
            let (id, name) = (base.id(), branch_name(&branch.reference));
            match rows.iter_mut().find(|(_, known)| known == name) {
                None => rows.push((id, name.into())),
                Some(row) if Some(&id) == self.chosen.as_ref() => row.0 = id,
                Some(_) => {}
            }
        }
        rows
    }
}

/// Two rows with the same name would be a riddle.
fn tell_apart(base: &mut Base, others: &[(f64, Base)]) {
    let Base::Branch(branch) = base else { return };
    let is_there = others.iter().any(|(_, base)| base.label() == branch.name);
    if let Some(place) = place(&branch.reference).filter(|_| is_there) {
        let rest = branch.spoken.split_off(branch.name.len());
        branch.name = format!("{} ({place})", branch.name);
        branch.spoken = format!("{}{rest}", branch.name);
    }
}

/// What the daemon has to know to make a worktree.
#[derive(Debug, Clone, PartialEq)]
pub struct Checkout {
    pub action: Action,
    pub reference: Option<String>,
    pub change: Option<ChangeRequestCheckoutSource>,
    /// For daemons that know no other host than GitHub.
    pub github_number: Option<i64>,
}

impl Checkout {
    pub fn of(base: &Base, action: Action) -> Self {
        match base {
            Base::Branch(branch) => {
                let reference = match action {
                    Action::BranchOff => &branch.reference,
                    Action::CheckOut => branch_name(&branch.reference),
                };
                Self {
                    action,
                    reference: Some(reference.into()),
                    change: None,
                    github_number: None,
                }
            }
            Base::Change(change) => {
                let source = change.checkout();
                let reference = change.branch().map(str::trim);
                let reference = reference.filter(|name| !name.is_empty());
                let is_github = source.forge.as_deref() == Some("github");
                Self {
                    action,
                    reference: reference.map(Into::into),
                    github_number: is_github.then_some(change.number),
                    change: Some(source),
                }
            }
        }
    }
}
