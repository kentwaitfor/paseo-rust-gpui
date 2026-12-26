//! Which project a new workspace belongs to.

use paseo_protocol::WorkspaceProjectDescriptorPayloadProjectKind as Kind;

use crate::collation::{by_name, by_text};
use crate::key::ProjectKey;
use crate::project::{Host, Keys, name_of, shared_key};

/// A project that can have one more workspace.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Candidate {
    pub key: ProjectKey,
    /// What the daemon calls it.
    pub id: String,
    pub name: String,
    pub folder: String,
    pub is_git: bool,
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
            shared: None,
        }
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
        let Some(told) = &host.told else {
            return Self::default();
        };
        let keys = Keys::new(told.projects.iter().copied()).of_host(host.id, told);
        let own = told.projects.iter().map(|project| Candidate {
            key: keys[&*project.project_id].clone(),
            id: project.project_id.clone(),
            name: name_of(project),
            folder: project.project_root_path.clone(),
            is_git: project.project_kind == Kind::Git,
            shared: shared_key(project).map(Into::into),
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

/// How the user came to the new workspace.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Wish {
    pub project: Option<Candidate>,
    pub no_project: bool,
}

#[derive(Debug, Clone, Default)]
pub struct Choosing {
    wish: Wish,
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

    /// `last` is the project of the workspace that was open last.
    pub fn follow(&mut self, offer: Offer<'_>, last: Option<&str>) {
        let Candidates { all, others } = offer.projects;
        let find = |id: &str| all.iter().find(|project| project.id == id);
        let other = |id: &str| others.iter().find(|project| project.id == id);
        let now = self.now.as_ref();
        let told = now.and_then(|now| known(now, all));
        if let Some(picked) = &self.picked {
            let own = find(&picked.id).or_else(|| same_row(picked, all));
            if let Some(project) = own.or(told) {
                self.now = Some(project.clone());
                self.picked = own.cloned().or(self.picked.take());
                return;
            }
            self.picked = None;
        }
        let wanted = self.wish.project.as_ref();
        let usual = wanted.and_then(|own| match other(&own.id) {
            Some(told) => known(told, all),
            None => known(own, all).or(Some(own)),
        });
        let told_last = || last.and_then(|id| known(find(id).or_else(|| other(id))?, all));
        let usual = usual.or_else(told_last);
        // The daemon told too late that it can't have one.
        let late = now.filter(|now| wanted.is_some_and(|own| own.id == now.id));
        let late = late.and_then(|now| other(&now.id).filter(|told| told.key == now.key));
        self.now = usual.or(told).or(late).or(all.first()).cloned();
    }

    pub fn choice(&self, offer: Offer<'_>) -> Choice {
        let is_empty = offer.is_complete && offer.projects.all.is_empty();
        let starts_without = self.picked.is_none() && (self.wish.no_project || is_empty);
        if offer.has_no_project && (self.picked_no_project || starts_without) {
            return Choice::NoProject;
        }
        self.now.clone().map_or(Choice::Nothing, Choice::Project)
    }

    pub fn pick(&mut self, project: &Candidate) {
        self.picked_no_project = false;
        self.picked = Some(project.clone());
        self.now = Some(project.clone());
    }

    pub fn pick_no_project(&mut self, offer: Offer<'_>, last: Option<&str>) {
        self.picked_no_project = true;
        self.picked = None;
        self.now = None;
        self.follow(offer, last);
    }
}

/// The one that has its row in the lists now.
fn same_row<'a>(own: &Candidate, all: &'a [Candidate]) -> Option<&'a Candidate> {
    let is_same = |project: &&Candidate| project.key == own.key && project.shared == own.shared;
    own.shared.as_ref()?;
    all.iter().find(is_same)
}

/// The same one as the daemon tells of it now, or else another copy of it.
fn known<'a>(own: &Candidate, all: &'a [Candidate]) -> Option<&'a Candidate> {
    let same = all.iter().find(|project| project.id == own.id);
    same.or_else(|| {
        let shared = own.shared.as_ref()?;
        all.iter()
            .find(|project| project.shared.as_ref() == Some(shared))
    })
}
