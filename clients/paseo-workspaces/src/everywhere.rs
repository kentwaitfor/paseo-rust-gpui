//! All workspaces on all daemons, for somebody who looks for one of them.

use std::collections::BTreeMap;
use std::sync::Arc;

use paseo_client::chat::Time;
use paseo_protocol::CreationSnapshotWorkspace;

use crate::change::ChangeRequest;
use crate::collation::by_text;
use crate::key::{HostId, ProjectKey};
use crate::project::{Host, Keys};
use crate::workspace::Workspace;

/// All workspaces, project by project, with those that belong to none at the end.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Everywhere {
    pub workspaces: Vec<Found>,
    projects: BTreeMap<ProjectKey, String>,
    keys: BTreeMap<(HostId, String), ProjectKey>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Found {
    pub workspace: Arc<Workspace>,
    /// What its user called it, or else its name.
    pub title: String,
    pub project: Option<(ProjectKey, String)>,
    /// The number of its pull request.
    pub change_request: Option<u64>,
    /// Since when the daemon says that it is as it is, whatever its agents do.
    pub since: Option<Time>,
    /// Not started by the user.
    pub is_background: bool,
}

impl Everywhere {
    /// `name` tells what the user calls a daemon.
    pub fn of(hosts: &[Host<'_>], name: impl Fn(&HostId) -> String) -> Self {
        let known = hosts.iter();
        let known: Vec<_> = known
            .filter_map(|host| Some((host, host.told.as_ref()?)))
            .collect();
        let projects = known.iter().flat_map(|(_, told)| &told.projects);
        let mut all_keys = Keys::new(projects.copied());
        let mut keys = BTreeMap::new();
        // The name, and whether somebody gave the project one of their own.
        let mut names = BTreeMap::<ProjectKey, (String, bool)>::new();
        for (host, told) in &known {
            let own = all_keys.of_host(host.id, told);
            for project in &told.projects {
                let key = &own[&*project.project_id];
                keys.insert((host.id.clone(), project.project_id.clone()), key.clone());
                let own_name = project
                    .project_custom_name
                    .as_ref()
                    .and_then(Option::as_ref);
                let has_own = own_name.is_some_and(|name| !name.is_empty());
                // The original shows the first name here, not the user's own.
                let said = (project.project_display_name.clone(), has_own);
                match names.get_mut(key) {
                    Some(name) if has_own && !name.1 => *name = said,
                    Some(_) => {}
                    None => {
                        names.insert(key.clone(), said);
                    }
                }
            }
        }
        let names: BTreeMap<_, _> = names
            .into_iter()
            .map(|(key, (name, _))| (key, name))
            .collect();

        let mut found = vec![];
        for (host, told) in &known {
            for said in &told.workspaces {
                let project = match &said.project_id {
                    None => None,
                    Some(id) => match keys.get(&(host.id.clone(), id.clone())) {
                        Some(key) => Some((key.clone(), names[key].clone())),
                        // Without its project, it waits until the daemon tells of that.
                        None => continue,
                    },
                };
                found.push((name(host.id), Found::new(said, host, project)));
            }
        }
        found.sort_by(|(a_host, a), (b_host, b)| match (&a.project, &b.project) {
            (None, None) => std::cmp::Ordering::Equal,
            (None, Some(_)) => std::cmp::Ordering::Greater,
            (Some(_), None) => std::cmp::Ordering::Less,
            (Some((a_key, a_name)), Some((b_key, b_name))) => by_text(a_name, b_name)
                .then_with(|| by_text(&a_key.0, &b_key.0))
                .then_with(|| by_text(a_host, b_host))
                .then_with(|| by_text(&a.workspace.key.host.0, &b.workspace.key.host.0)),
        });
        Self {
            workspaces: found.into_iter().map(|(_, found)| found).collect(),
            projects: names,
            keys,
        }
    }

    /// A project by the id that a daemon gives it, and its name.
    pub fn project(&self, host: &HostId, id: &str) -> Option<(&ProjectKey, &str)> {
        let key = self.keys.get(&(host.clone(), id.to_owned()))?;
        Some((key, &self.projects[key]))
    }
}

impl Found {
    fn new(
        said: &CreationSnapshotWorkspace,
        host: &Host<'_>,
        project: Option<(ProjectKey, String)>,
    ) -> Self {
        let text = |text: &Option<Option<String>>| {
            let text = text.as_ref().and_then(Option::as_ref);
            text.filter(|text| !text.is_empty()).cloned()
        };
        let request = said.github_runtime.as_ref().and_then(Option::as_ref);
        let request = request.and_then(|request| request.pull_request.as_ref()?.as_ref());
        let number = request.and_then(|request| {
            let said = request.number.as_ref().map(|number| number.0 as u64);
            said.or_else(|| Some(ChangeRequest::read(request)?.number))
        });
        let key = project.as_ref().map(|(key, _)| key.clone());
        let activity = host.activities.get(said.id.trim());
        Self {
            workspace: Arc::new(Workspace::new(said, host.id, key, activity)),
            title: text(&said.title).unwrap_or_else(|| said.name.clone()),
            project,
            change_request: number,
            since: text(&said.status_entered_at).and_then(|time| Time::parse(&time)),
            is_background: said.background == Some(true),
        }
    }
}
