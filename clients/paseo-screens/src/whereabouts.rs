//! What the daemons hear of what the user is with.

use paseo_client::presence::Focus;
use paseo_workspaces::{HostId, TabKey, TerminalKey};

use crate::Screens;

/// A terminal got the keyboard.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct TookKeyboard;

#[derive(Debug, Default)]
pub(crate) struct Whereabouts {
    /// The settings or another page cover the workspace.
    pub(crate) is_behind: bool,
    /// The only daemon that knows of something.
    told: Option<(HostId, Focus)>,
    /// The terminal that got the keyboard last, such as one in the explorer. It counts until
    /// something else comes to the front.
    typing: Option<(TerminalKey, Option<TabKey>)>,
}

impl Whereabouts {
    pub(crate) fn forget(&mut self, host: &HostId) {
        self.told.take_if(|(told, _)| told == host);
    }
}

impl Screens {
    pub(crate) fn hear_keyboard(&mut self, terminal: TerminalKey) {
        self.whereabouts.typing = Some((terminal, self.in_front()));
        self.tell_focus();
    }

    /// As in Paseo, the tab counts also while a sheet lies over it.
    fn in_front(&self) -> Option<TabKey> {
        self.shown_key().filter(|_| !self.whereabouts.is_behind)
    }

    pub(crate) fn tell_focus(&mut self) {
        let front = self.in_front();
        let typing = &mut self.whereabouts.typing;
        typing.take_if(|(_, before)| *before != front);
        let host = front.as_ref().map(|front| front.workspace.host.clone());
        let terminal = typing.as_ref().map(|(terminal, _)| terminal.clone());
        let terminal = terminal.or_else(|| front.as_ref()?.terminal());
        let focus = Focus {
            agent: front
                .and_then(|front| front.agent())
                .map(|agent| agent.id().to_string()),
            terminal: terminal.map(|terminal| terminal.id().to_string()),
        };
        let now = host.map(|host| (host, focus));
        if self.whereabouts.told == now {
            return;
        }
        let before = std::mem::replace(&mut self.whereabouts.told, now.clone());
        let left = before.filter(|(host, _)| now.as_ref().is_none_or(|(now, _)| now != host));
        let left = left.map(|(host, _)| (host, Focus::default()));
        for (host, focus) in left.into_iter().chain(now) {
            if let Some(daemon) = self.hosts.daemon(&host) {
                daemon.set_focus(focus);
            }
        }
    }
}
