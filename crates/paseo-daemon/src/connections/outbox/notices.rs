//! Tells the client that the user should look at an agent.

use paseo_core::agents::notices::Presence;
use paseo_protocol::{
    ClientHeartbeatMessage, DaemonFrame, SessionEventSubscription as Event, SessionOutboundMessage,
};

use super::Outbox;
use crate::connections::provider_requests::Old;
use crate::connections::server_info::session;
use crate::connections::{Daemon, describe_agent};
use crate::updates::Notice;

impl Outbox {
    /// Notes what the client says about its user.
    pub fn see(&self, seen: ClientHeartbeatMessage) {
        let at = seen.last_activity_at.parse::<jiff::Timestamp>().ok();
        self.wanted().presence = Some(Presence {
            visible: seen.app_visible,
            agent: seen.focused_agent_id,
            active_at: at.map(|at| at.as_millisecond()),
        });
    }

    /// Where the user is. `None` if this client does not notify them.
    pub fn presence(&self) -> Option<Presence> {
        let wanted = self.wanted();
        let notifies = match self.form.old {
            Some(_) => !wanted.agents.is_empty(),
            None => !wanted.notifying.is_empty(),
        };
        let presence = wanted.presence.as_ref();
        presence.filter(|_| notifies).cloned()
    }

    /// Tells the client that the user should look at an agent. One subscription at most notifies.
    pub(super) fn notice(&self, notice: &Notice, daemon: &Daemon) -> Vec<DaemonFrame> {
        let mut notifies = daemon.screens.notifies(notice) == Some(self.id);
        let server = &daemon.identity.server_id;
        let mut messages = vec![];
        for id in self.followers(Event::AgentAttentionRequired) {
            let may = id
                .as_ref()
                .is_none_or(|id| self.wanted().notifying.contains(id));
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
        let notifies = daemon.screens.notifies(notice) == Some(self.id);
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
