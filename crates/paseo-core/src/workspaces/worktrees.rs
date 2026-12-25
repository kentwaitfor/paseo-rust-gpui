//! Workspaces in worktrees that Paseo made for them.

use super::{Checkout, CreateError, Folder, Managed, Ours, Surroundings, Wishes, Workspaces};
use crate::git::Source;

/// A worktree that was made for a new workspace.
pub struct NewWorktree<'a> {
    /// The folder that somebody wants a worktree of.
    pub source: &'a str,
    /// `source` is in a folder that Paseo made for a workspace.
    pub is_managed: bool,
    /// The first folder of the repository.
    pub repository: &'a Folder<'a>,
    pub root: &'a str,
    /// The folder in it that stands for `source`.
    pub cwd: &'a str,
    pub branch: &'a str,
    /// The full name of what the branch is compared with.
    pub base: &'a str,
    /// Whose code is in it, if the user does not trust it.
    pub untrusted: Option<Source>,
}

impl Workspaces {
    /// Makes a workspace for a new worktree, in the project of the folder that it comes from. Returns its id.
    pub fn create_in_worktree(
        &mut self,
        new: &NewWorktree,
        around: &Surroundings,
        mut wishes: Wishes,
    ) -> Result<String, CreateError> {
        self.decide_background(&mut wishes)?;
        let project = match &wishes.project {
            Some(id) => self.usable_project(id)?,
            None => self.source_project(new, around)?,
        };
        if let Some(index) = self
            .projects
            .iter()
            .position(|one| one.project_id == project)
        {
            self.follow_project(index, new.repository, around);
        }
        let checkout = Checkout::Git {
            root: new.root.into(),
            branch: Some(new.branch.into()),
            remote: None,
            main_root: Some(new.repository.path.into()),
            ours: Some(Ours {
                base: Some(new.base.into()),
                untrusted: new.untrusted.clone(),
            }),
        };
        let folder = Folder {
            path: new.cwd,
            real_path: new.cwd,
            checkout: &checkout,
            managed: Managed::Outside,
        };
        let id = self.add(&folder, Some(project), around, wishes);
        if let Some(workspace) = self.workspaces.last_mut() {
            workspace.is_paseo_owned_worktree = true;
        }
        Ok(id)
    }

    fn source_project(
        &mut self,
        new: &NewWorktree,
        around: &Surroundings,
    ) -> Result<String, CreateError> {
        if new.is_managed || new.repository.managed != Managed::Outside {
            return Err(CreateError::FromManaged);
        }
        let at = |folder: &str| {
            let mut active = self.workspaces.iter().filter(|one| self.is_active(one));
            active.find(|one| one.cwd == folder)
        };
        if let Some(workspace) = at(new.source).or_else(|| at(new.repository.path)) {
            let project = workspace.project_id.clone();
            return project.ok_or(CreateError::FromProjectless);
        }
        let project = self.project_at(new.repository, around);
        project.ok_or(CreateError::FromManaged)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::workspaces::WorkspaceKind;

    const REPOSITORY: Checkout = Checkout::Git {
        root: String::new(),
        branch: None,
        remote: None,
        main_root: None,
        ours: None,
    };

    fn create(known: &mut Workspaces, source: &str, wishes: Wishes) -> Result<String, CreateError> {
        let repository = Folder {
            path: "/code/repo",
            real_path: "/code/repo",
            checkout: &REPOSITORY,
            managed: Managed::Outside,
        };
        let new = NewWorktree {
            source,
            is_managed: source.starts_with("/made"),
            repository: &repository,
            root: "/trees/fix",
            cwd: "/trees/fix/app",
            branch: "fix",
            base: "refs/heads/main",
            untrusted: None,
        };
        let around = Surroundings {
            server_id: "srv",
            now: "2026-01-01T00:00:00.000Z",
            random_id: &|| known_id(source),
        };
        known.create_in_worktree(&new, &around, wishes)
    }

    fn known_id(source: &str) -> String {
        format!("{:016x}", source.len())
    }

    #[test]
    fn a_workspace_in_a_worktree_is_in_the_project_of_its_source() {
        let mut known = Workspaces::default();
        let id = create(&mut known, "/code/repo", Wishes::default()).unwrap();
        let made = known.workspaces[0].clone();
        assert_eq!((&*made.workspace_id, made.name()), (&*id, "fix"));
        assert_eq!(made.kind, WorkspaceKind::Worktree);
        assert_eq!(made.cwd, "/trees/fix/app");
        assert_eq!(made.worktree_root.as_deref(), Some("/trees/fix"));
        assert_eq!(made.main_repo_root.as_deref(), Some("/code/repo"));
        assert_eq!(made.base_branch.as_deref(), Some("refs/heads/main"));
        assert!(made.is_paseo_owned_worktree);
        assert_eq!(known.projects[0].root_path, "/code/repo");

        // A worktree of a worktree stays in the same project, also if that is not at the repository.
        known.projects[0].root_path = "/elsewhere".into();
        create(&mut known, "/trees/fix/app", Wishes::default()).unwrap();
        assert_eq!(known.workspaces[1].project_id, made.project_id);
        assert_eq!(known.projects.len(), 1);
    }

    #[test]
    fn only_a_workspace_in_a_worktree_that_was_made_owns_one() {
        let mut known = Workspaces::default();
        create(&mut known, "/code/repo", Wishes::default()).unwrap();
        let around = Surroundings {
            server_id: "srv",
            now: "2026-01-01T00:00:00.000Z",
            random_id: &|| "0".repeat(16),
        };
        let open = |known: &mut Workspaces, path: &str, root: &str, main: Option<&str>| {
            let checkout = Checkout::Git {
                root: root.into(),
                branch: None,
                remote: None,
                main_root: main.map(str::to_owned),
                // A note alone is no reason to delete a worktree with its workspace.
                ours: main.map(|_| Ours::default()),
            };
            let folder = Folder {
                path,
                real_path: path,
                checkout: &checkout,
                managed: Managed::Outside,
            };
            known.open(&folder, &around);
            let mut all = known.workspaces.iter();
            let found = all.find(|one| one.cwd == path);
            found.unwrap().is_paseo_owned_worktree
        };
        let repo = Some("/code/repo");
        assert!(open(&mut known, "/trees/fix/lib", "/trees/fix", repo));
        assert!(!open(&mut known, "/trees/own", "/trees/own", repo));
        assert!(!open(
            &mut known,
            "/trees/fix/a",
            "/trees/fix",
            Some("/other")
        ));
        // The worktree is gone, and Git finds something of the user around it.
        assert!(open(&mut known, "/trees/fix/app", "/trees/fix", repo));
        assert!(!open(&mut known, "/trees/fix/app", "/trees", repo));
        assert!(!open(&mut known, "/trees/fix/app", "/trees/fix", repo));
    }

    #[test]
    fn some_sources_have_no_project_to_give() {
        let mut known = Workspaces::default();
        let refused = create(&mut known, "/made/wks_1", Wishes::default());
        assert_eq!(refused, Err(CreateError::FromManaged));
        create(&mut known, "/code/repo", Wishes::default()).unwrap();
        known.workspaces[0].project_id = None;
        let refused = create(&mut known, "/trees/fix/app", Wishes::default());
        assert_eq!(refused, Err(CreateError::FromProjectless));
        let project = Some("gone".to_owned());
        let wishes = Wishes {
            project,
            ..Wishes::default()
        };
        let refused = create(&mut known, "/code/repo", wishes);
        assert_eq!(refused, Err(CreateError::UnknownProject("gone".into())));
    }
}
