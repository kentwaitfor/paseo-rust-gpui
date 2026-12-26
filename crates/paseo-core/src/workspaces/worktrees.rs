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
            None => self.source_project(new.source, new.is_managed, new.repository, around)?,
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
        Ok(self.add(&folder, Some(project), around, wishes))
    }

    /// Makes another workspace in a worktree that Paseo made, in the project of the repository. Returns its id.
    pub fn create_in_known_worktree(
        &mut self,
        folder: &Folder,
        repository: &Folder,
        around: &Surroundings,
        mut wishes: Wishes,
    ) -> Result<String, CreateError> {
        self.decide_background(&mut wishes)?;
        let is_managed = folder.managed != Managed::Outside;
        let project = self.source_project(folder.path, is_managed, repository, around)?;
        Ok(self.add(folder, Some(project), around, wishes))
    }

    /// `source` is a folder in the repository.
    fn source_project(
        &mut self,
        source: &str,
        is_managed: bool,
        repository: &Folder,
        around: &Surroundings,
    ) -> Result<String, CreateError> {
        if is_managed || repository.managed != Managed::Outside {
            return Err(CreateError::FromManaged);
        }
        let at = |folder: &str| {
            let mut active = self.workspaces.iter().filter(|one| self.is_active(one));
            active.find(|one| one.cwd == folder)
        };
        if let Some(workspace) = at(source).or_else(|| at(repository.path)) {
            let project = workspace.project_id.clone();
            return project.ok_or(CreateError::FromProjectless);
        }
        let project = self.project_at(repository, around);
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
    fn a_second_workspace_in_a_worktree_stays_in_the_project_of_the_repository() {
        let mut known = Workspaces::default();
        create(&mut known, "/code/repo", Wishes::default()).unwrap();
        let ours = Checkout::Git {
            root: "/trees/fix".into(),
            branch: Some("fix".into()),
            remote: None,
            main_root: Some("/code/repo".into()),
            ours: Some(Ours::default()),
        };
        let at = |path: &'static str, checkout| Folder {
            path,
            real_path: path,
            checkout,
            managed: Managed::Outside,
        };
        let around = Surroundings {
            server_id: "srv",
            now: "2026-01-01T00:00:00.000Z",
            random_id: &|| "0".repeat(16),
        };
        let main = REPOSITORY;
        let (folder, repository) = (at("/trees/fix", &ours), at("/code/repo", &main));
        let made = known.create_in_known_worktree(&folder, &repository, &around, Wishes::default());
        let id = made.unwrap();
        let first = known.workspaces[0].project_id.clone();
        let second = known.workspaces.iter().find(|one| one.workspace_id == id);
        assert_eq!(second.unwrap().project_id, first);
        assert_eq!((known.workspaces.len(), known.projects.len()), (2, 1));
    }

    #[test]
    fn a_workspace_owns_a_worktree_as_long_as_git_and_its_place_say_so() {
        let mut known = Workspaces::default();
        let around = Surroundings {
            server_id: "srv",
            now: "2026-01-01T00:00:00.000Z",
            random_id: &|| "0".repeat(16),
        };
        let mut open = |checkout: &Checkout| {
            let folder = Folder {
                path: "/trees/fix/app",
                real_path: "/trees/fix/app",
                checkout,
                managed: Managed::Outside,
            };
            known.open(&folder, &around);
            let found = &known.workspaces[0];
            let main = found.main_repo_root.clone().unwrap_or_default();
            (found.is_paseo_owned_worktree, found.kind, main)
        };
        let git = |main: Option<&str>, ours: bool| Checkout::Git {
            root: "/trees/fix".into(),
            branch: None,
            remote: None,
            main_root: main.map(str::to_owned),
            ours: ours.then(Ours::default),
        };
        let worktree = WorkspaceKind::Worktree;
        let repo = Some("/code/repo");
        // Nobody has to have made it with Paseo.
        let owned = (true, worktree, "/code/repo".to_owned());
        assert_eq!(open(&git(repo, true)), owned);
        let other = (false, worktree, "/code/repo".to_owned());
        assert_eq!(open(&git(repo, false)), other);
        assert_eq!(open(&git(repo, true)), owned);
        // A repository without worktrees at such a place.
        let itself = (true, worktree, "/trees/fix".to_owned());
        assert_eq!(open(&git(None, true)), itself);
        let local = (false, WorkspaceKind::LocalCheckout, String::new());
        assert_eq!(open(&git(None, false)), local);
        assert!(!open(&Checkout::None).0);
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
