//! On which daemon a new workspace is made.

use paseo_protocol::{CreationSnapshotWorkspace, CreationSnapshotWorkspaceProjectKind as Kind};

use super::projects::Candidates;
use crate::key::HostId;
use crate::project::Host;

/// How it stands with the connection to a daemon.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Reach {
    Online,
    /// The app still tries for the first time.
    Unknown,
    Away,
}

/// What speaks for a daemon.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Standing<'a> {
    pub host: &'a HostId,
    pub reach: Reach,
    /// Whether it has a project that can have one more workspace.
    pub has_projects: bool,
    /// Whether the last open workspace belongs to a project of it that can have one more.
    pub has_last: bool,
}

impl<'a> Standing<'a> {
    /// `last` is the workspace that was open last, if this daemon has it.
    pub fn of(host: &Host<'a>, reach: Reach, last: Option<&CreationSnapshotWorkspace>) -> Self {
        let all = Candidates::of(host);
        Self {
            host: host.id,
            reach,
            has_projects: !all.all.is_empty(),
            has_last: last.is_some_and(|last| takes_one_more(last, host, &all)),
        }
    }
}

fn takes_one_more(last: &CreationSnapshotWorkspace, host: &Host<'_>, all: &Candidates) -> bool {
    let is_said = |text: Option<&str>| text.is_some_and(|text| !text.trim().is_empty());
    let has_project =
        is_said(last.project_id.as_deref()) && is_said(last.project_root_path.as_deref());
    let Some(kind) = last.project_kind.as_ref().filter(|_| has_project) else {
        return false;
    };
    let shared = last.project.as_ref().map(|project| &*project.project_key);
    let id = last.project_id.as_deref().unwrap_or_default().trim();
    // The workspace can say something else than its project.
    *kind == Kind::Git || host.adds_workspaces || all.has(id, shared)
}

/// The daemon for a new workspace. Until the user picks one, it can become another one while the
/// app connects.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct HostChoice {
    /// Where the user came from.
    wanted: Option<HostId>,
    usual: Option<HostId>,
    /// It counts again when it comes back.
    picked: Option<HostId>,
    now: Option<HostId>,
}

impl HostChoice {
    pub fn new(wanted: Option<HostId>) -> Self {
        Self {
            wanted,
            ..Self::default()
        }
    }

    /// Hears of all daemons that are saved, in their order.
    pub fn follow(&mut self, all: &[Standing<'_>]) {
        let all = All {
            all,
            wanted: self.wanted.as_ref(),
        };
        let next = all.best();
        let now = self.usual.as_ref().and_then(|now| all.find(now));
        self.usual = match (now, next) {
            (Some(now), Some(next)) if !all.is_better(next, now) => Some(now.host.clone()),
            (_, next) => next.map(|next| next.host.clone()),
        };
        let picked = self.picked.as_ref();
        let picked = picked.filter(|picked| all.find(picked).is_some());
        self.now = picked.or(self.usual.as_ref()).cloned();
    }

    pub fn pick(&mut self, host: HostId) {
        self.now = Some(host.clone());
        self.picked = Some(host);
    }

    /// None as long as there is no daemon.
    pub fn chosen(&self) -> Option<&HostId> {
        self.now.as_ref()
    }
}

struct All<'a> {
    all: &'a [Standing<'a>],
    wanted: Option<&'a HostId>,
}

impl<'a> All<'a> {
    fn find(&self, host: &HostId) -> Option<&'a Standing<'a>> {
        self.all.iter().find(|own| own.host == host)
    }

    fn wanted(&self) -> Option<&'a Standing<'a>> {
        self.find(self.wanted?)
    }

    fn last(&self) -> Option<&'a Standing<'a>> {
        self.all.iter().find(|own| own.has_last)
    }

    fn best(&self) -> Option<&'a Standing<'a>> {
        let is_online = |own: &&Standing| own.reach == Reach::Online;
        let has_projects = |own: &&Standing| own.has_projects;
        let online = || self.all.iter().filter(is_online);
        let only = |fits: &dyn Fn(&Standing) -> bool| {
            let mut all = self.all.iter().filter(|own| own.has_projects && fits(own));
            all.next().filter(|_| all.next().is_none())
        };
        self.wanted()
            .or_else(|| self.last().filter(is_online))
            .or_else(|| online().find(has_projects))
            .or_else(|| online().next())
            .or_else(|| only(&|own| own.reach != Reach::Away))
            .or_else(|| self.last())
            .or_else(|| only(&|_| true))
            .or_else(|| self.all.first())
    }

    /// Whether it is worth it to go to another daemon while the user looks at the page.
    fn is_better(&self, next: &Standing, now: &Standing) -> bool {
        let is_online = |own: &Standing| own.reach == Reach::Online;
        let is = |own: Option<&Standing>| own.is_some_and(|own| own.host == next.host);
        let nobody_is_online = || !self.all.iter().any(is_online);
        let (is_there, was_there) = (is_online(next), is_online(now));
        is_there && !was_there
            || is(self.wanted())
            || is(self.last()) && (is_there || nobody_is_online())
            || now.reach == Reach::Away && next.has_projects && next.reach != Reach::Away
            || !now.has_projects && next.has_projects && (!was_there || is_there)
    }
}
