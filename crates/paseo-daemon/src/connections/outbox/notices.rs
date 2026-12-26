//! Tells the client that the user should look at an agent or a terminal.

use paseo_core::agents::notices::Presence;
use paseo_protocol::{
    ClientHeartbeatMessage, DaemonFrame, SessionEventSubscription as Event, SessionOutboundMessage,
    TerminalAttentionRequired, TerminalAttentionRequiredPayload,
    TerminalAttentionRequiredPayloadReason as TerminalReason,
};

use paseo_terminals::{Attention, Opened};

use super::{Outbox, Wanted, WantedTerminals};
use crate::connections::provider_requests::Old;
use crate::connections::server_info::session;
use crate::connections::{Daemon, describe_agent};
use crate::terminals::Places;
use crate::updates::{Notice, TerminalNotice, Told};

impl Outbox {
    /// Notes what the client says about its user.
    pub fn see(&self, seen: ClientHeartbeatMessage) {
        let at = seen.last_activity_at.parse::<jiff::Timestamp>().ok();
        let agent = seen.focused_agent_id.clone();
        let before = self.wanted().presence.replace(Presence {
            visible: seen.app_visible,
            agent: seen.focused_agent_id,
            terminal: seen.focused_terminal_id.flatten(),
            active_at: at.map(|at| at.as_millisecond()),
        });
        // Clients say this every few seconds.
        if before.and_then(|before| before.agent) != agent {
            self.looks_elsewhere();
        }
    }

    /// Notes the address of the phone that this client is on.
    pub fn on_phone(&self, token: Option<String>) {
        self.wanted().phone = token;
    }

    pub fn phone(&self) -> Option<String> {
        self.wanted().phone.clone()
    }

    /// Where the user is. `None` if this client does not notify them about agents.
    pub fn presence(&self) -> Option<Presence> {
        let wanted = self.wanted();
        let notifies = match self.form.old {
            Some(_) => !wanted.agents.is_empty(),
            None => wanted.notifies(Event::AgentAttentionRequired),
        };
        let presence = wanted.presence.as_ref();
        presence.filter(|_| notifies).cloned()
    }

    /// The same about a terminal. An old client hears only of those in its lists.
    pub fn presence_for(&self, terminal: &Opened, places: &Places) -> Option<Presence> {
        let wanted = self.wanted();
        let notifies = match self.form.old {
            Some(_) => wanted.lists(terminal, places),
            None => wanted.notifies(Event::TerminalAttentionRequired),
        };
        let presence = wanted.presence.as_ref();
        presence.filter(|_| notifies).cloned()
    }

    fn may_notify(&self, subscription: &str, event: Event) -> bool {
        let wanted = self.wanted();
        let mut notifying = wanted.notifying.iter();
        notifying.any(|(id, about)| id == subscription && *about == event)
    }

    /// Tells the client that the user should look at a terminal.
    pub(super) async fn terminal_notice(
        &self,
        notice: &TerminalNotice,
        daemon: &Daemon,
    ) -> Vec<DaemonFrame> {
        let event = Event::TerminalAttentionRequired;
        let places = daemon.workspaces.places().await;
        let notifies = daemon.screens.told_of_terminal(notice, &places);
        let mut notifies = notifies == Told::Client(self.id);
        let followers = match self.form.old {
            Some(_) if self.wanted().lists(&notice.terminal, &places) => vec![None],
            Some(_) => vec![],
            None => self.followers(event),
        };
        let mut messages = vec![];
        for id in followers {
            let may = id.as_ref().is_none_or(|id| self.may_notify(id, event));
            let notify = notifies && may;
            notifies &= !notify;
            let reason = match notice.reason {
                Attention::Finished => TerminalReason::Finished,
                Attention::NeedsInput => TerminalReason::NeedsInput,
            };
            let terminal = notice.terminal.clone();
            let message = TerminalAttentionRequired {
                r#type: Default::default(),
                payload: TerminalAttentionRequiredPayload {
                    subscription_id: id,
                    server_id: Some(daemon.identity.server_id.clone()),
                    terminal_id: terminal.id.to_string(),
                    cwd: terminal.cwd,
                    workspace_id: Some(terminal.workspace),
                    reason,
                    title: notice.title().into(),
                    body: terminal.name,
                    should_notify: notify,
                },
            };
            let message = Box::new(message);
            messages.push(session(SessionOutboundMessage::TerminalAttentionRequired(
                message,
            )));
        }
        messages
    }

    /// Tells the client that the user should look at an agent. One subscription at most notifies.
    pub(super) fn notice(&self, notice: &Notice, daemon: &Daemon) -> Vec<DaemonFrame> {
        let mut notifies = daemon.screens.told(notice) == Told::Client(self.id);
        let server = &daemon.identity.server_id;
        let mut messages = vec![];
        for id in self.followers(Event::AgentAttentionRequired) {
            let may = id
                .as_ref()
                .is_none_or(|id| self.may_notify(id, Event::AgentAttentionRequired));
            let notify = notifies && may;
            notifies &= !notify;
            let message = describe_agent::notice(notice, id, notify, server);
            let message = Box::new(message);
            messages.push(session(SessionOutboundMessage::AgentAttentionRequired(
                message,
            )));
        }
        messages
    }

    /// Old clients hear this about the agents in their list, also without asking for it. Those that
    /// get every conversation hear it as a part of the conversation.
    pub(super) async fn old_notice(
        &self,
        old: Old,
        notice: &Notice,
        daemon: &Daemon,
    ) -> Vec<DaemonFrame> {
        // The connection that notifies the user is decided for every client.
        let notifies = daemon.screens.told(notice) == Told::Client(self.id);
        let Ok(agent) = daemon.agents.get(&notice.agent).await else {
            return vec![];
        };
        if !self.lists(&agent, daemon).await {
            return vec![];
        }
        let server = &daemon.identity.server_id;
        let message = if old.asks_for_conversations {
            let message = describe_agent::notice(notice, None, notifies, server);
            SessionOutboundMessage::AgentAttentionRequired(Box::new(message))
        } else {
            let message = describe_agent::old_notice(notice, &agent.provider, notifies, server);
            SessionOutboundMessage::AgentStream(Box::new(message))
        };
        vec![session(message)]
    }
}

impl Wanted {
    fn notifies(&self, event: Event) -> bool {
        self.notifying.iter().any(|(_, about)| *about == event)
    }

    /// Whether the client follows a list that has this terminal.
    fn lists(&self, terminal: &Opened, places: &Places) -> bool {
        self.terminals.iter().any(|WantedTerminals { filter, .. }| {
            let workspace = filter.workspace.as_ref();
            let folder = filter.cwd.as_ref();
            workspace.is_none_or(|workspace| *workspace == terminal.workspace)
                && folder.is_none_or(|folder| places.lists(folder, &terminal.cwd))
        })
    }
}
