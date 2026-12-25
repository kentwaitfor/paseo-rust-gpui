//! Makes a worktree for a new workspace, also from a pull request.

use paseo_core::git::{NewName, Wanted};
use paseo_core::workspaces::Wishes;

use crate::adapters::git::NotMade;
use crate::code_hosts::{CodeHosts, There};
use crate::workspaces::{Directory, Entry, OpenError, Source};

/// The only kind of code host that the daemon knows so far.
const GITHUB: &str = "github";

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
    workspaces.create_in_worktree(source, wishes).await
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
    let there = hosts.find(folder, Some(&report), folder).await.ok();
    let is_found = there.is_some();
    match named.filter(|named| named != GITHUB) {
        Some(asked) if is_found => Err(NotMade::OtherHost {
            asked,
            found: GITHUB,
        }),
        Some(asked) => Err(NotMade::UnknownHost(asked)),
        None => Ok(there.unwrap_or_else(|| There::github(folder))),
    }
}
