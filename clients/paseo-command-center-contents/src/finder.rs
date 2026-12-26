use std::time::Duration;

use paseo_archive::{AgentPage, History, Pause, Place, Search, Ticket, Wants, WorkspacePage};
use paseo_client::Failure;
use paseo_command_center::Tab;
use paseo_command_center_entries::Paseo;
use paseo_command_center_view::{CenterView, Contents, Waits};
use paseo_protocol::{
    DirectorySuggestionsRequest, DirectorySuggestionsResponse, FetchAgentHistoryRequestMessage,
    FetchAgentHistoryResponseMessage, WorkspaceArchiveListRequest, WorkspaceArchiveListResponse,
};
use paseo_workspaces::{HostId, WorkspaceKey};

use crate::archive::InArchive;
use crate::files::InFiles;
use crate::known::{Host, Link};
use crate::{FilesTicket, Hosts, Rows, wire};

/// What the command center shows, and what is typed in it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Look {
    pub typed: String,
    /// `None` while a list of its own is open.
    pub tab: Option<Tab>,
    pub is_for_files: bool,
}

/// What the user has around the command center.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Around {
    /// The open workspace.
    pub open: Option<WorkspaceKey>,
    /// The sidebar shows workspaces that the user did not start.
    pub shows_background: bool,
}

/// Finds what the command center lists, and asks the hosts for what the app does not know.
///
/// After each call that changes something, send what [`Self::take_asks`] and [`Self::take_waits`]
/// give, and show [`Self::contents`].
#[derive(Debug, Default)]
pub struct Finder {
    hosts: Hosts,
    around: Around,
    open: Option<Open>,
}

#[derive(Debug)]
struct Open {
    look: Look,
    rows: Rows,
    archive: InArchive,
    files: InFiles,
    asks: Vec<Ask>,
    waits: Vec<(Duration, Wait)>,
}

/// A question for a host. Bring the answer to [`Finder::answer`], also if there is none.
#[derive(Debug)]
pub enum Ask {
    Workspaces(
        HostId,
        WorkspaceArchiveListRequest,
        Ticket<WorkspacePage<HostId>>,
    ),
    Agents(
        Place<HostId>,
        FetchAgentHistoryRequestMessage,
        Ticket<AgentPage<HostId>>,
    ),
    History(
        HostId,
        FetchAgentHistoryRequestMessage,
        Ticket<History<HostId>>,
    ),
    Files(HostId, DirectorySuggestionsRequest, FilesTicket),
}

impl Ask {
    /// The one that has to answer.
    pub fn host(&self) -> &HostId {
        match self {
            Self::Workspaces(host, ..) | Self::History(host, ..) | Self::Files(host, ..) => host,
            Self::Agents(place, ..) => &place.host,
        }
    }
}

/// The answer to an [`Ask`], with what came along.
#[derive(Debug)]
pub enum Answer {
    Workspaces(
        HostId,
        Ticket<WorkspacePage<HostId>>,
        Result<WorkspaceArchiveListResponse, Failure>,
    ),
    Agents(
        Place<HostId>,
        Ticket<AgentPage<HostId>>,
        Result<FetchAgentHistoryResponseMessage, Failure>,
    ),
    History(
        HostId,
        Ticket<History<HostId>>,
        Result<FetchAgentHistoryResponseMessage, Failure>,
    ),
    Files(FilesTicket, Result<DirectorySuggestionsResponse, Failure>),
}

/// Somebody may still be typing. Bring it back to [`Finder::go_on`] after its time.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Wait(For);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum For {
    Archive(Pause),
    Files(FilesTicket),
}

impl Look {
    /// Of a tab where nothing is typed yet.
    pub fn on(tab: Tab) -> Self {
        Self {
            tab: Some(tab),
            ..Self::default()
        }
    }

    pub fn for_files() -> Self {
        Self {
            is_for_files: true,
            ..Self::default()
        }
    }

    /// `None` while the command center is closed.
    pub fn of(center: &CenterView<Paseo>) -> Option<Self> {
        Some(Self {
            typed: center.typed()?.to_owned(),
            tab: center.tab(),
            is_for_files: center.is_for_files(),
        })
    }

    pub(crate) fn is_typed(&self) -> bool {
        !paseo_text_match::trim(&self.typed).is_empty()
    }
}

impl Finder {
    /// Follows what the command center shows. It opens with the first look, and closes without one.
    pub fn look(&mut self, look: Option<Look>) {
        let Some(look) = look else {
            self.open = None;
            return;
        };
        let open = self.open.get_or_insert_with(|| Open {
            look: Look::default(),
            rows: Rows::of(&self.hosts),
            archive: InArchive::new(self.around.clone(), &self.hosts),
            files: InFiles::default(),
            asks: vec![],
            waits: vec![],
        });
        open.look = look;
        open.archive.follow(&open.look, &self.hosts);
        open.ask_archive();
        open.follow_files(&self.around, &self.hosts);
    }

    pub fn set_around(&mut self, around: Around) {
        self.around = around;
        if let Some(open) = &mut self.open {
            open.follow_files(&self.around, &self.hosts);
        }
    }

    /// A host told something, or came or went.
    pub fn set_hosts(&mut self, hosts: Hosts) {
        let before = std::mem::replace(&mut self.hosts, hosts);
        let Some(open) = &mut self.open else { return };
        open.rows = Rows::of(&self.hosts);
        open.archive.update(&self.hosts);
        open.ask_archive();
        let is_connected = |hosts: &Hosts, id| {
            let host: Option<&Host> = hosts.get(id);
            host.is_some_and(|host| host.link == Link::Connected)
        };
        let has_connected = open
            .files
            .host()
            .is_some_and(|host| !is_connected(&before, host) && is_connected(&self.hosts, host));
        if has_connected && let Some(ticket) = open.files.ask_again() {
            open.ask_files(ticket);
        }
        open.follow_files(&self.around, &self.hosts);
    }

    /// The end of the list came into view.
    pub fn load_older(&mut self, with_agents: bool) {
        if let Some(open) = &mut self.open {
            open.archive.load_older(with_agents);
            open.ask_archive();
        }
    }

    pub fn take_asks(&mut self) -> Vec<Ask> {
        let open = self.open.as_mut();
        open.map(|open| std::mem::take(&mut open.asks))
            .unwrap_or_default()
    }

    pub fn take_waits(&mut self) -> Vec<(Duration, Wait)> {
        let open = self.open.as_mut();
        open.map(|open| std::mem::take(&mut open.waits))
            .unwrap_or_default()
    }

    pub fn go_on(&mut self, Wait(wait): Wait) {
        let Some(open) = &mut self.open else { return };
        match wait {
            For::Archive(pause) => {
                open.archive.search.go_on(pause);
                open.ask_archive();
            }
            For::Files(ticket) => open.ask_files(ticket),
        }
    }

    pub fn answer(&mut self, answer: Answer) {
        let Some(open) = &mut self.open else { return };
        let search = &mut open.archive.search;
        match answer {
            Answer::Workspaces(host, ticket, answer) => {
                let page = answer.map(|answer| wire::workspace_page(&host, answer));
                let page = page.map_err(|failure| wire::own_words(&failure));
                search.answer(ticket, page, &self.hosts);
            }
            Answer::Agents(place, ticket, answer) => {
                let page = answer.map(|answer| wire::agent_page(&place, answer));
                let page = page.map_err(|failure| failure.to_string());
                search.answer(ticket, page, &self.hosts);
            }
            Answer::History(host, ticket, answer) => {
                let past = answer.map(|answer| wire::past(&host, answer));
                let past = past.map_err(|failure| wire::own_words(&failure));
                search.answer(ticket, past, &self.hosts);
            }
            Answer::Files(ticket, answer) => open.files.answer(ticket, answer),
        }
        open.ask_archive();
    }

    /// Everything that comes from the hosts. The entries, the visits and what is on its way back
    /// from the archive are for the caller to add.
    pub fn contents(&self) -> Contents<Paseo> {
        let around = Contents {
            open: self.around.open.clone(),
            shows_background: self.around.shows_background,
            ..Contents::default()
        };
        let Some(open) = &self.open else {
            return around;
        };
        let Open {
            look,
            rows,
            archive,
            files,
            ..
        } = open;
        let mut pictures = rows.pictures.clone();
        let search = &archive.search;
        let is_new = archive.is_asked() && !search.has_landed();
        // Without anything typed, the whole archive comes at once.
        let is_landing = is_new && look.tab == Some(Tab::Archived) && !look.is_typed();
        let mut archived = vec![];
        if archive.is_asked() && !is_landing {
            let found = search.rows();
            archived.extend(found.map(|found| rows.found(found, &mut pictures)));
        }
        let latest = archive.preview();
        let latest = latest
            .into_iter()
            .flat_map(|preview| preview.rows(&self.hosts));
        let latest_archived = latest.map(|one| rows.archived(one, &mut pictures));
        let latest_archived = latest_archived.collect();
        let failure = search.failures().next().filter(|_| archive.is_asked());
        let error = failure.map(|failure| &*failure.reason);
        let error = error.or_else(|| files.error());
        Contents {
            workspaces: rows.workspaces.clone(),
            latest_archived,
            archived,
            pictures,
            files: files.paths().to_vec(),
            waits: Waits {
                workspaces: self.hosts.0.iter().any(Host::is_loading),
                archive: archive.is_asked() && search.is_pending(),
                archive_is_new: is_new,
                files: files.is_loading(),
            },
            error: error.map(|error| error.to_owned().into()),
            ..around
        }
    }
}

impl Open {
    fn ask_archive(&mut self) {
        let search = &mut self.archive.search;
        for wants in search.take_wants() {
            self.asks.push(match wants {
                Wants::Workspaces(query, ticket) => {
                    let request = wire::workspaces(&query);
                    Ask::Workspaces(query.host, request, ticket)
                }
                Wants::Agents(query, ticket) => {
                    let request = wire::agents(&query);
                    Ask::Agents(query.place, request, ticket)
                }
                Wants::History {
                    host,
                    typed,
                    ticket,
                } => Ask::History(host, wire::history(typed), ticket),
            });
        }
        if let Some(pause) = search.pause() {
            let wait = Wait(For::Archive(pause));
            if !self.waits.iter().any(|(_, other)| *other == wait) {
                self.waits.push((Search::<HostId>::PAUSE, wait));
            }
        }
    }

    fn follow_files(&mut self, around: &Around, hosts: &Hosts) {
        let asks = self.files.follow(&self.look, around.open.as_ref(), hosts);
        if let Some((pause, ticket)) = asks {
            self.waits.push((pause, Wait(For::Files(ticket))));
        }
    }

    fn ask_files(&mut self, ticket: FilesTicket) {
        if let Some((workspace, request)) = self.files.request(ticket) {
            let host = workspace.host.clone();
            self.asks.push(Ask::Files(host, request, ticket));
        }
    }
}
