//! What the user can choose for a new workspace, and what comes of it.
//!
//! [`Choosing`] knows its project, [`Setup`] where its agents work, and [`Bases`] what a new worktree
//! starts from. [`source`] tells the daemon all of that.

mod base;
mod projects;
mod setup;

use paseo_protocol::{
    WorkspaceCreateRequestSource as Source, WorkspaceCreateRequestSourceDirectory as Directory,
    WorkspaceCreateRequestSourceManagedDirectory as ManagedDirectory,
    WorkspaceCreateRequestSourceWorktree as Worktree,
};

pub use base::{
    Action, Base, BaseId, Bases, Branch, Checkout, Kind, branch_name, number_of, usual_base,
};
pub use projects::{Candidate, Candidates, Choice, Choosing, Offer, Wish};
pub use setup::{Around, Existing, Held, Isolation, Place, Setup, existing, holder, without_home};

/// Where the daemon makes the workspace.
#[derive(Debug, Clone, PartialEq)]
pub enum At {
    NoProject,
    /// In this folder of the project.
    Folder(String),
    Worktree {
        /// The name of its folder.
        name: String,
        /// Without it, the worktree starts a new branch where the daemon wants.
        checkout: Option<Checkout>,
    },
}

/// `project` counts only for a workspace that belongs to one.
pub fn source(at: At, project: &Candidate) -> Source {
    let id = Some(project.id.clone());
    match at {
        At::NoProject => Source::ManagedDirectory(Box::new(ManagedDirectory {
            kind: Default::default(),
        })),
        At::Folder(path) => Source::Directory(Box::new(Directory {
            kind: Default::default(),
            path,
            project_id: id,
        })),
        At::Worktree { name, checkout } => {
            let (action, own) = match checkout {
                Some(own) => (Some(own.action.into()), Some(own)),
                None => (None, None),
            };
            let own = own.map(|own| (own.reference, own.change, own.github_number));
            let (reference, change, github_number) = own.unwrap_or_default();
            Source::Worktree(Box::new(Worktree {
                kind: Default::default(),
                cwd: Some(project.folder.clone()),
                project_id: id,
                action,
                ref_name: reference,
                base_branch: None,
                branch_name: None,
                checkout_source: change,
                github_pr_number: github_number,
                worktree_slug: Some(name),
            }))
        }
    }
}
