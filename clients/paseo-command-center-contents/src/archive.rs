use paseo_archive::{Known, Pages, Preview, Scope, Search};
use paseo_command_center::Tab;
use paseo_workspaces::HostId;

use crate::known::{Hosts, place};
use crate::{Around, Look};

/// The search in the archive from when the command center opens until it closes.
#[derive(Debug)]
pub(crate) struct InArchive {
    pub(crate) search: Search<HostId>,
    /// As of when it opened. Neither changes until it closes.
    around: Around,
    /// What was asked for last. `None` while the archive has nothing to do with what is open.
    asked: Option<(String, Scope<HostId>)>,
    /// The latest ones, for the tab that ends with them.
    preview: Option<(Tab, Preview<HostId>)>,
}

impl InArchive {
    pub(crate) fn new(around: Around, hosts: &Hosts) -> Self {
        Self {
            search: Search::new(hosts),
            around,
            asked: None,
            preview: None,
        }
    }

    pub(crate) const fn is_asked(&self) -> bool {
        self.asked.is_some()
    }

    pub(crate) fn preview(&self) -> Option<&Preview<HostId>> {
        self.preview.as_ref().map(|(_, preview)| preview)
    }

    /// Asks for what the command center lists now.
    pub(crate) fn follow(&mut self, look: &Look, hosts: &Hosts) {
        let ends_with = look
            .tab
            .filter(|tab| !look.is_typed() && matches!(tab, Tab::All | Tab::Workspaces));
        if ends_with != self.preview.as_ref().map(|(tab, _)| *tab) {
            self.preview =
                ends_with.map(|tab| (tab, Preview::new(hosts, self.around.shows_background)));
        }
        let Some(scope) = self.scope(look) else {
            self.asked = None;
            return;
        };
        let ask = (look.typed.clone(), scope);
        if self.asked.as_ref() != Some(&ask) {
            self.search.ask(&ask.0, ask.1.clone(), hosts);
            self.asked = Some(ask);
        }
    }

    fn scope(&self, look: &Look) -> Option<Scope<HostId>> {
        let is_typed = look.is_typed();
        match look.tab? {
            Tab::Archived => Some(Scope {
                // Whoever looks for a workspace wants it, whoever started it.
                with_background: is_typed || self.around.shows_background,
                agents_of: self.around.open.as_ref().map(place),
            }),
            Tab::All | Tab::Workspaces if is_typed => Some(Scope {
                with_background: true,
                agents_of: None,
            }),
            Tab::All | Tab::Workspaces | Tab::Actions => None,
        }
    }

    pub(crate) fn load_older(&mut self, with_agents: bool) {
        if self.is_asked() {
            self.search.load_older(if with_agents {
                Pages::All
            } else {
                Pages::OnlyWorkspaces
            });
        }
    }

    pub(crate) fn update(&mut self, hosts: &impl Known<HostId>) {
        self.search.update(hosts);
    }
}
