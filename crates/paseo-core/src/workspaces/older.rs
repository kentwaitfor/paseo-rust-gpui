//! Workspaces for agents from before every agent had one.

use serde_json::Map;

use super::remote::project_name;
use super::{
    Checkout, Folder, Placement, Project, ProjectKind, Surroundings, Workspace, Workspaces,
    last_part, project_key,
};

/// What matters here about an agent.
#[derive(Debug, Clone, Default)]
pub struct Resident {
    /// An absolute path without `..` or a slash at the end.
    pub cwd: String,
    pub workspace: Option<String>,
    pub archived: bool,
    pub created_at: String,
    pub updated_at: String,
}

impl Workspaces {
    /// Whether the agent's folder gets a workspace and a project if it has none yet. Workspaces
    /// without a project, and those whose folder belongs to Paseo, stay as they are.
    pub fn wants_place(&self, resident: &Resident) -> bool {
        let named = resident.workspace.as_deref();
        let named = named.and_then(|id| self.workspaces.iter().find(|one| one.workspace_id == id));
        let known = named.or_else(|| self.at(&resident.cwd));
        let special =
            known.is_some_and(|one| one.project_id.is_none() || one.is_paseo_owned_directory);
        !resident.archived && !special
    }

    /// Makes sure that a folder in which agents worked from `since` to `until` has a workspace
    /// and a project. Paseo gave such projects their key or their folder as an id.
    pub fn place(&mut self, folder: &Folder, since: &str, until: &str, around: &Surroundings) {
        let key = project_key(folder.real_path, folder.checkout, around.server_id);
        let root_path = project_root(folder);
        let project_id = match key.starts_with("remote:") {
            true => key.clone(),
            false => root_path.clone(),
        };
        let known = self.projects.iter_mut();
        match known.into_iter().find(|one| one.project_id == project_id) {
            Some(project) => {
                if since < project.created_at.as_str() {
                    project.created_at = since.into();
                }
                if until > project.updated_at.as_str() {
                    project.updated_at = until.into();
                }
            }
            None => self.projects.push(Project {
                project_id: project_id.clone(),
                root_path,
                kind: match folder.checkout {
                    Checkout::None => ProjectKind::NonGit,
                    Checkout::Git { .. } => ProjectKind::Git,
                },
                display_name: project_name(folder),
                project_key: Some(key),
                custom_name: None,
                custom_icon_revision: None,
                created_at: since.into(),
                updated_at: until.into(),
                archived_at: None,
                extra: Map::new(),
            }),
        }

        let here = self.at(folder.path);
        if here.is_some_and(|one| one.project_id.as_ref() == Some(&project_id)) {
            return;
        }
        let new_id = || format!("wks_{}", (around.random_id)());
        let id = here.map_or_else(new_id, |one| one.workspace_id.clone());
        let placement = Placement::of(folder.path, folder.checkout);
        let name = placement.branch.clone();
        let workspace = Workspace {
            workspace_id: id.clone(),
            project_id: Some(project_id),
            cwd: folder.path.into(),
            kind: placement.kind,
            display_name: name.unwrap_or_else(|| last_part(folder.path)),
            title: None,
            branch: placement.branch,
            worktree_root: placement.worktree_root,
            base_branch: None,
            is_paseo_owned_worktree: false,
            is_paseo_owned_directory: false,
            main_repo_root: placement.main_repo_root,
            created_at: since.into(),
            updated_at: until.into(),
            archived_at: None,
            auto_archived_change_request_url: None,
            pinned_at: None,
            metadata: Map::new(),
            labels: vec![],
            background: false,
            parent_workspace_id: None,
            extra: Map::new(),
        };
        let mut known = self.workspaces.iter_mut();
        match known.find(|one| one.workspace_id == id) {
            Some(one) => *one = workspace,
            None => self.workspaces.push(workspace),
        }
    }

    /// The workspace of an agent that does not name one: the oldest at its folder, or else at the
    /// closest folder above it. The user's home does not own what is below it. An agent that is
    /// not archived does not get an archived workspace.
    pub fn owner(&self, resident: &Resident, user_home: &str) -> Option<&str> {
        let cwd = resident.cwd.as_str();
        let owns = |place: &str| {
            let below = cwd.strip_prefix(place);
            let below = below.is_some_and(|rest| place == "/" || rest.starts_with('/'));
            place == cwd || (below && place != user_home)
        };
        let known = self.workspaces.iter();
        let mut owners: Vec<_> = known
            .filter(|one| resident.archived || one.archived_at.is_none())
            .filter(|one| owns(&one.cwd))
            .collect();
        // The first one stays first among equals.
        owners.sort_by(|a, b| {
            let deepest = b.cwd.len().cmp(&a.cwd.len());
            deepest.then_with(|| a.created_at.cmp(&b.created_at))
        });
        owners.first().map(|one| &*one.workspace_id)
    }

    fn at(&self, cwd: &str) -> Option<&Workspace> {
        self.workspaces.iter().rfind(|one| one.cwd == cwd)
    }
}

/// The folder of the project: the same one in the repository's first folder, if this is an extra
/// worktree.
fn project_root(folder: &Folder) -> String {
    let Checkout::Git {
        root,
        main_root: Some(main),
        ..
    } = folder.checkout
    else {
        return folder.path.into();
    };
    let below = folder.real_path.strip_prefix(root.as_str());
    format!("{main}{}", below.unwrap_or_default())
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;

    use super::*;
    use crate::workspaces::Managed;

    fn place(known: &mut Workspaces, path: &str, checkout: &Checkout, day: u32) {
        let next = Cell::new(known.workspaces.len());
        known.place(
            &Folder {
                path,
                real_path: path,
                checkout,
                managed: Managed::Outside,
            },
            &format!("2026-01-0{day}"),
            &format!("2026-02-0{day}"),
            &Surroundings {
                server_id: "srv",
                now: "now",
                random_id: &|| next.replace(next.get() + 1).to_string(),
            },
        );
    }

    fn git(root: &str, remote: Option<&str>, main: Option<&str>) -> Checkout {
        Checkout::Git {
            root: root.into(),
            branch: Some("main".into()),
            remote: remote.map(str::to_owned),
            main_root: main.map(str::to_owned),
            ours: None,
        }
    }

    #[test]
    fn folders_of_older_agents_get_workspaces_and_share_projects() {
        let mut known = Workspaces::default();
        let remote = Some("git@github.com:Owner/Name.git");
        place(&mut known, "/plain", &Checkout::None, 1);
        place(&mut known, "/a", &git("/a", remote, None), 3);
        place(&mut known, "/b", &git("/b", remote, Some("/a")), 2);
        place(&mut known, "/b/sub", &git("/b", None, Some("/a")), 4);
        let before = known.clone();
        place(&mut known, "/plain", &Checkout::None, 1);
        assert_eq!(known, before);

        let projects = known.projects.iter();
        let projects: Vec<_> = projects
            .map(|one| (&*one.project_id, &*one.root_path, one.name()))
            .collect();
        let want = [
            ("/plain", "/plain", "plain"),
            ("remote:github.com/owner/name", "/a", "Owner/Name"),
            ("/a/sub", "/a/sub", "sub"),
        ];
        assert_eq!(projects, want);
        let shared = &known.projects[1];
        assert_eq!(shared.created_at, "2026-01-02");
        assert_eq!(shared.updated_at, "2026-02-03");
        let workspaces = known.workspaces.iter();
        let names: Vec<_> = workspaces.map(|one| (&*one.cwd, one.name())).collect();
        let want = [
            ("/plain", "plain"),
            ("/a", "main"),
            ("/b", "main"),
            ("/b/sub", "main"),
        ];
        assert_eq!(names, want);
    }

    #[test]
    fn an_agent_belongs_to_the_closest_workspace() {
        let mut known = Workspaces::default();
        for (path, day) in [("/top", 1), ("/top/a", 2), ("/top/a/b", 3), ("/top/a", 4)] {
            place(&mut known, path, &Checkout::None, day);
        }
        known.workspaces[2].archived_at = Some("t".into());
        let owner = |cwd: &str, archived| {
            let resident = Resident {
                cwd: cwd.into(),
                archived,
                ..Resident::default()
            };
            known.owner(&resident, "/top").map(str::to_owned)
        };
        let is = |number: &str| Some(format!("wks_{number}"));
        assert_eq!(owner("/top", false), is("0"));
        assert_eq!(owner("/top/other", false), None);
        assert_eq!(owner("/top/ab", false), None);
        assert_eq!(owner("/top/a/b/c", false), is("1"));
        assert_eq!(owner("/top/a/b/c", true), is("2"));
    }

    #[test]
    fn archived_agents_and_folders_that_belong_to_paseo_get_no_project() {
        let mut known = Workspaces::default();
        place(&mut known, "/a", &Checkout::None, 1);
        let mut resident = Resident {
            cwd: "/a".into(),
            ..Resident::default()
        };
        assert!(known.wants_place(&resident));
        known.workspaces[0].is_paseo_owned_directory = true;
        assert!(!known.wants_place(&resident));
        resident.cwd = "/b".into();
        assert!(known.wants_place(&resident));
        resident.workspace = Some("wks_0".into());
        assert!(!known.wants_place(&resident));
        resident.workspace = None;
        resident.archived = true;
        assert!(!known.wants_place(&resident));
    }
}
