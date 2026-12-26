//! Which project a new workspace belongs to.

use paseo_protocol::WorkspaceProjectDescriptorPayloadProjectKind as Kind;

use crate::collation::{by_name, by_text};
use crate::key::{HostId, ProjectHome, ProjectKey};
use crate::project::{Host, merged, shared_key};

/// A project that can have one more workspace.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Candidate {
    pub key: ProjectKey,
    /// What the daemon calls it.
    pub id: String,
    pub name: String,
    pub folder: String,
    pub is_git: bool,
    /// All daemons that have it, with what they call it.
    homes: Vec<ProjectHome>,
    /// Copies of a repository have the same.
    shared: Option<String>,
}

impl Candidate {
    /// One that the daemon has not told of yet, such as a project that was just added.
    pub fn untold(host: &str, id: &str, name: &str, folder: &str) -> Self {
        let name = Some(name.trim()).filter(|name| !name.is_empty());
        Self {
            key: ProjectKey(serde_json::json!([host, id]).to_string()),
            id: id.into(),
            name: name.unwrap_or(id).into(),
            folder: folder.trim().into(),
            // It may be one, and nobody has to choose again when it is.
            is_git: true,
            homes: vec![ProjectHome {
                host: HostId(host.into()),
                id: id.into(),
            }],
            shared: None,
        }
    }

    /// What this daemon calls it, if it has it.
    fn id_at(&self, host: &HostId) -> Option<&str> {
        let home = self.homes.iter().find(|home| home.host == *host)?;
        Some(&home.id)
    }

    /// Whether both have the same row in the lists, or are the same project of some daemon.
    fn is_at_home_of(&self, other: &Self) -> bool {
        self.key == other.key || self.homes.iter().any(|home| other.homes.contains(home))
    }

    /// The same, or a copy of the same repository.
    fn is_like(&self, other: &Self) -> bool {
        let is_copy = self.shared.is_some() && self.shared == other.shared;
        is_copy || self.is_at_home_of(other)
    }
}

/// The projects of a daemon.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Candidates {
    /// Those that can have one more, in the order of their names.
    pub all: Vec<Candidate>,
    /// Those that can't.
    pub others: Vec<Candidate>,
}

impl Candidates {
    pub fn of(host: &Host<'_>) -> Self {
        Self::among(std::slice::from_ref(host), host.id)
    }

    /// The projects of the `chosen` one of these daemons. What is the same on several daemons has one
    /// name on all of them.
    pub fn among(hosts: &[Host<'_>], chosen: &HostId) -> Self {
        let known = hosts
            .iter()
            .filter_map(|host| Some((host, host.told.as_ref()?)));
        let known: Vec<_> = known.collect();
        let Some(at) = known.iter().position(|(host, _)| host.id == chosen) else {
            return Self::default();
        };
        let (host, told) = known[at];
        let (projects, keys) = merged(&known);
        let own = told.projects.iter().map(|said| {
            let project = &projects[&keys[at][&*said.project_id]];
            Candidate {
                key: project.key.clone(),
                id: said.project_id.clone(),
                name: project.name.clone(),
                folder: said.project_root_path.clone(),
                is_git: said.project_kind == Kind::Git,
                homes: project.homes.clone(),
                shared: shared_key(said).map(Into::into),
            }
        });
        let (mut all, others): (Vec<_>, Vec<_>) =
            own.partition(|project| project.is_git || host.adds_workspaces);
        all.sort_by(|a, b| {
            let by_key = || by_text(&a.key.0, &b.key.0);
            by_name(&a.name, &b.name).then_with(by_key)
        });
        Self { all, others }
    }

    /// Whether this one, or a copy of the same repository, can have one more.
    pub(super) fn has(&self, id: &str, shared: Option<&str>) -> bool {
        let is_copy = |own: &Candidate| own.shared.is_some() && own.shared.as_deref() == shared;
        self.all.iter().any(|own| own.id == id || is_copy(own))
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Choice {
    Project(Candidate),
    /// This daemon doesn't have it any more, but another one does. Nothing can be made in it, as in
    /// the original, until the user chooses another one.
    Gone(Candidate),
    /// In a folder of its own, which the daemon makes.
    NoProject,
    /// The daemon has no project that can have one, or has not told yet.
    Nothing,
}

/// What there is to choose from.
#[derive(Debug, Clone, Copy)]
pub struct Offer<'a> {
    pub projects: &'a Candidates,
    /// Whether the daemon has told of all of them.
    pub is_complete: bool,
    pub has_no_project: bool,
}

/// The projects that a new workspace usually belongs to, as their own daemons tell of them now.
#[derive(Debug, Clone, Copy, Default)]
pub struct Usual<'a> {
    /// The one that the user came with. Only its own daemon knows whose copy it is.
    pub wanted: Option<&'a Candidate>,
    /// That of the workspace that was open last.
    pub last: Option<&'a Candidate>,
}

/// How the user came to the new workspace.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Wish {
    pub project: Option<Candidate>,
    pub no_project: bool,
}

#[derive(Debug, Clone, Default)]
pub struct Choosing {
    wish: Wish,
    /// Where the workspace gets made. None as long as there is only one daemon.
    host: Option<HostId>,
    now: Option<Candidate>,
    /// It comes back when the daemon has it again, also if another copy had to take its place.
    picked: Option<Candidate>,
    picked_no_project: bool,
}

impl Choosing {
    pub fn new(wish: Wish) -> Self {
        Self {
            wish,
            ..Self::default()
        }
    }

    /// To the projects of another daemon. What the user picked stays, if that one has it too, and is
    /// there again for the way back.
    pub fn go_to(&mut self, host: HostId) {
        if self.host.as_ref() != Some(&host) && self.picked.is_none() {
            self.now = None;
        }
        self.host = Some(host);
    }

    /// `last` is the project of the workspace that was open last, if the same daemon has that.
    pub fn follow(&mut self, offer: Offer<'_>, last: Option<&str>) {
        let Candidates { all, others } = offer.projects;
        let is_last = |own: &&Candidate| last == Some(&own.id);
        let last = all.iter().chain(others).find(is_last);
        self.follow_from(offer, Usual { wanted: None, last });
    }

    /// The same, where the usual ones can be of other daemons.
    pub fn follow_from(&mut self, offer: Offer<'_>, usual: Usual<'_>) {
        let Candidates { all, others } = offer.projects;
        let host = self.host.clone();
        let host = host.as_ref();
        let known = |own: &Candidate| known(own, all, host);
        let told = self.now.as_ref().and_then(known);
        if let Some(picked) = &self.picked {
            let own = same(picked, all, host).or_else(|| same_row(picked, all));
            if let Some(project) = own.or(told) {
                self.now = Some(project.clone());
                self.picked = own.cloned().or(self.picked.take());
                return;
            }
        }
        let is_usual = self.picked.take().is_none();
        let other = |own: &Candidate| same(own, others, host);
        let is_here = |own: &&Candidate| host.is_none_or(|host| own.id_at(host).is_some());
        let wanted = usual.wanted.or(self.wish.project.as_ref());
        let from_wish = wanted.and_then(|own| match other(own) {
            Some(told) => known(told),
            None => known(own).or(Some(own).filter(is_here)),
        });
        let start = from_wish.or_else(|| known(usual.last?));
        // Another copy of the wanted one doesn't replace what is there already.
        let is_close = |start: &&Candidate| {
            wanted.is_some_and(|own| own.is_at_home_of(start))
                || usual.last.is_some_and(|own| own.is_like(start))
        };
        // The daemon told too late that it can't have one.
        let now = self.now.as_ref().filter(|now| is_usual && is_here(now));
        let late = now.filter(|now| wanted.is_some_and(|own| own.id == now.id));
        let late = late.and_then(|now| other(now).filter(|told| told.key == now.key));
        let close = start.filter(is_close);
        let gone = self.now.as_ref().filter(|_| is_usual);
        let gone = gone.and_then(|now| wanted.filter(|own| own.key == now.key && !is_here(own)));
        self.now = close
            .or(told)
            .or(late)
            .or(gone)
            .or(start)
            .or(all.first())
            .cloned();
    }

    pub fn choice(&self, offer: Offer<'_>) -> Choice {
        let is_empty = offer.is_complete && offer.projects.all.is_empty();
        let starts_without = self.picked.is_none() && (self.wish.no_project || is_empty);
        if offer.has_no_project && (self.picked_no_project || starts_without) {
            return Choice::NoProject;
        }
        let Some(now) = self.now.clone() else {
            return Choice::Nothing;
        };
        let host = self.host.as_ref();
        match host.is_none_or(|host| now.id_at(host).is_some()) {
            true => Choice::Project(now),
            false => Choice::Gone(now),
        }
    }

    pub fn pick(&mut self, project: &Candidate) {
        self.picked_no_project = false;
        self.picked = Some(project.clone());
        self.now = Some(project.clone());
    }

    pub fn pick_no_project(&mut self, offer: Offer<'_>, last: Option<&str>) {
        self.leave_project();
        self.follow(offer, last);
    }

    /// The same, for who [follows](Self::follow_from) by themselves after that.
    pub fn leave_project(&mut self) {
        self.picked_no_project = true;
        self.picked = None;
        self.now = None;
    }
}

/// The one that has its row in the lists now.
fn same_row<'a>(own: &Candidate, all: &'a [Candidate]) -> Option<&'a Candidate> {
    let is_same = |project: &&Candidate| project.key == own.key && project.shared == own.shared;
    own.shared.as_ref()?;
    all.iter().find(is_same)
}

/// The same one as the daemon tells of it now.
fn same<'a>(own: &Candidate, all: &'a [Candidate], host: Option<&HostId>) -> Option<&'a Candidate> {
    let id = match host {
        Some(host) => own.id_at(host)?,
        None => &own.id,
    };
    all.iter().find(|project| project.id == id)
}

/// The same one, or else another copy of it.
fn known<'a>(
    own: &Candidate,
    all: &'a [Candidate],
    host: Option<&HostId>,
) -> Option<&'a Candidate> {
    let same = same(own, all, host).or_else(|| same_row(own, all));
    same.or_else(|| {
        let shared = own.shared.as_ref()?;
        all.iter()
            .find(|project| project.shared.as_ref() == Some(shared))
    })
}
