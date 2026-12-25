//! Makes a worktree for a new workspace, also from a pull request.

use paseo_core::git::{NewName, Urgency, Wanted};
use paseo_core::remotes::HostKind;
use paseo_core::workspaces::Wishes;

use crate::adapters::git::{self, NotMade};
use crate::code_hosts::{CodeHosts, There};
use crate::workspaces::{Directory, Entry, OpenError, Source};

/// What a client wants.
pub struct Wish {
    /// A folder in the repository. Without one, the project says where that is.
    pub folder: Option<String>,
    /// For the new folder.
    pub name: Option<String>,
    pub goal: Goal,
}

pub enum Goal {
    Branch(Wanted),
    PullRequest {
        number: u64,
        /// Paseo's name for the kind of code host, if the client says it.
        host: Option<String>,
        /// Counts more than what the code host calls the branch.
        head: Option<String>,
        place: Place,
    },
}

/// Where the commits of a pull request go.
pub enum Place {
    /// Into its own branch.
    Itself,
    /// Below a new branch, with this name if somebody chose one.
    NewBranch(Option<String>),
}

pub async fn make(
    workspaces: &Directory,
    hosts: &CodeHosts,
    wish: Wish,
    wishes: Wishes,
) -> Result<Entry, OpenError> {
    let Wish { folder, name, goal } = wish;
    let (folder, wanted) = match goal {
        Goal::Branch(wanted) => (folder, wanted),
        Goal::PullRequest {
            number,
            host,
            head,
            place,
        } => {
            let project = wishes.project.as_deref();
            let folder = workspaces.source_folder(folder, project).await?;
            if let Some(name) = name.as_deref().filter(|name| !name.is_empty()) {
                NewName::simplified(name).map_err(NotMade::from)?;
            }
            let there = there(workspaces, hosts, &folder, host).await?;
            let offered = hosts.offered(&there, number).await;
            let mut offered = offered.map_err(NotMade::from)?;
            let head = head.map(|head| head.trim().to_owned());
            if let Some(head) = head.filter(|head| !head.is_empty()) {
                offered.head = head;
            }
            let wanted = match place {
                Place::Itself => Wanted::Offered(offered),
                Place::NewBranch(name) => Wanted::After { name, offered },
            };
            (Some(folder), wanted)
        }
    };
    let source = Source {
        folder,
        name,
        wanted,
    };
    let work = Box::pin(workspaces.create_in_worktree(source, wishes));
    git::with_urgency(Urgency::High, work).await
}

/// The code host of a repository. As in Paseo, it is github.com if the repository does not say.
async fn there(
    workspaces: &Directory,
    hosts: &CodeHosts,
    folder: &str,
    named: Option<String>,
) -> Result<There, NotMade> {
    let report = workspaces.repository(folder).await;
    let report = report.ok().flatten().ok_or(NotMade::NoRepository)?;
    match (hosts.find(folder, Some(&report), folder).await, named) {
        (Ok(there), Some(asked)) if asked != there.kind().id() => Err(NotMade::OtherHost {
            asked,
            found: there.kind().id(),
        }),
        (Ok(there), _) => Ok(there),
        (Err(_), Some(asked)) if asked != HostKind::GitHub.id() => Err(NotMade::UnknownHost(asked)),
        (Err(_), _) => Ok(There::github(folder)),
    }
}
