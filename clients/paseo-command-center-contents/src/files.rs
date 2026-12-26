use std::rc::Rc;
use std::time::Duration;

use paseo_client::Failure;
use paseo_client::files::folders;
use paseo_protocol::{DirectorySuggestionsRequest, DirectorySuggestionsResponse};
use paseo_workspaces::{HostId, WorkspaceKey};

use crate::known::{Hosts, Link};
use crate::{Look, wire};

const PAUSE: Duration = Duration::from_millis(100);
const MOST: u32 = 100;

/// The search for files of the open workspace.
#[derive(Debug, Default)]
pub(crate) struct InFiles {
    asked: Option<Asked>,
    asks: u64,
    paths: Vec<Rc<str>>,
    is_loading: bool,
    /// The folder is still to come, with the workspaces of its host.
    awaits_folder: bool,
    error: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct Asked {
    of: Folder,
    typed: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct Folder {
    workspace: WorkspaceKey,
    path: String,
}

/// Brings an answer to where it is wanted. Without an answer, bring the reason.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FilesTicket(u64);

impl InFiles {
    /// Follows what is open, and says after which pause to ask, if there is anything new to ask.
    pub(crate) fn follow(
        &mut self,
        look: &Look,
        open: Option<&WorkspaceKey>,
        hosts: &Hosts,
    ) -> Option<(Duration, FilesTicket)> {
        self.awaits_folder = false;
        let wanted = self.wanted(look, open, hosts);
        if wanted == self.asked {
            return None;
        }
        self.asks += 1;
        self.error = None;
        let folder = |asked: &Option<Asked>| asked.as_ref().map(|asked| asked.of.clone());
        if folder(&wanted) != folder(&self.asked) {
            self.paths.clear();
        }
        self.is_loading = wanted.is_some();
        self.asked = wanted;
        self.asked.as_ref()?;
        let pause = if look.is_typed() {
            PAUSE
        } else {
            Duration::ZERO
        };
        Some((pause, FilesTicket(self.asks)))
    }

    fn wanted(&mut self, look: &Look, open: Option<&WorkspaceKey>, hosts: &Hosts) -> Option<Asked> {
        let open = open.filter(|_| look.is_for_files)?;
        let host = hosts.get(&open.host)?;
        let said = host.workspace(&open.id);
        let path = said.and_then(|said| said.workspace_directory.as_deref());
        let Some(path) = path.filter(|path| !path.trim().is_empty()) else {
            self.awaits_folder = !host.has_told_workspaces() && host.link != Link::Away;
            return None;
        };
        Some(Asked {
            of: Folder {
                workspace: open.clone(),
                path: path.to_owned(),
            },
            typed: look.typed.clone(),
        })
    }

    /// After its host connected again. What is there stays until the answer comes.
    pub(crate) fn ask_again(&mut self) -> Option<FilesTicket> {
        self.asked.as_ref()?;
        self.asks += 1;
        self.is_loading = true;
        self.error = None;
        Some(FilesTicket(self.asks))
    }

    pub(crate) fn host(&self) -> Option<&HostId> {
        Some(&self.asked.as_ref()?.of.workspace.host)
    }

    /// What to ask when the pause is over. `None` if it is something else by now.
    pub(crate) fn request(
        &self,
        ticket: FilesTicket,
    ) -> Option<(&WorkspaceKey, DirectorySuggestionsRequest)> {
        let asked = self.asked.as_ref().filter(|_| ticket.0 == self.asks)?;
        let request = folders::search(&asked.of.path, &asked.typed, MOST);
        let request = DirectorySuggestionsRequest {
            include_directories: Some(false),
            ..request
        };
        Some((&asked.of.workspace, request))
    }

    pub(crate) fn answer(
        &mut self,
        ticket: FilesTicket,
        answer: Result<DirectorySuggestionsResponse, Failure>,
    ) {
        if ticket.0 != self.asks {
            return;
        }
        self.is_loading = false;
        let found = answer.and_then(|answer| folders::found(&answer.payload));
        match found {
            Ok(found) => {
                let paths = found.into_iter().map(|file| file.path.replace('\\', "/"));
                self.paths = paths.map(Into::into).collect();
            }
            Err(failure) => {
                self.paths.clear();
                self.error = Some(wire::own_words(&failure));
            }
        }
    }

    pub(crate) fn paths(&self) -> &[Rc<str>] {
        &self.paths
    }

    pub(crate) const fn is_loading(&self) -> bool {
        self.is_loading || self.awaits_folder
    }

    pub(crate) fn error(&self) -> Option<&str> {
        self.error.as_deref()
    }
}
