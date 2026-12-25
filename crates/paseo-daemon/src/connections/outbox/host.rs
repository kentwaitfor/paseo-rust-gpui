//! News about the daemon itself, its settings and its clients.

use paseo_protocol::{
    ActivityLogMessage, ActivityLogPayload, ActivityLogPayloadType, DaemonClientsChanged,
    DaemonClientsChangedPayload, DaemonFrame, DaemonSessionSummary,
    SessionEventSubscription as Event, SessionOutboundMessage,
};
use uuid::Uuid;

use super::Outbox;
use crate::catalogs::Offer;
use crate::connections::server_info::session;
use crate::connections::{Daemon, describe_client, provider_requests, server_info, settings};

impl Outbox {
    /// Tells a client that asked for it about an error, beside the answer to its request.
    pub async fn log(&self, content: &str) {
        for subscription_id in self.followers(Event::ActivityLog) {
            let payload = ActivityLogPayload {
                subscription_id,
                id: Uuid::new_v4().to_string(),
                timestamp: format!("{:.3}", jiff::Timestamp::now()),
                r#type: ActivityLogPayloadType::Error,
                content: content.into(),
                metadata: None,
            };
            let message = ActivityLogMessage {
                r#type: Default::default(),
                payload,
            };
            self.send(SessionOutboundMessage::ActivityLog(Box::new(message)))
                .await;
        }
    }

    pub fn follow_clients(&self, subscription: String, programs: bool) {
        self.wanted().clients.push((subscription, programs));
    }

    /// The clients of the daemon, as this one sees them.
    pub fn clients(&self, daemon: &Daemon, programs: bool) -> Vec<DaemonSessionSummary> {
        let all = daemon.sessions.all();
        let all = all.iter().map(|session| &**session);
        describe_client::clients(all, &self.session.id, programs)
    }

    pub(super) fn client_list(&self, daemon: &Daemon) -> Vec<DaemonFrame> {
        let wanted = self.wanted().clients.clone();
        let message = |(subscription_id, programs)| {
            let payload = DaemonClientsChangedPayload {
                subscription_id,
                sessions: self.clients(daemon, programs),
            };
            let changed = DaemonClientsChanged {
                r#type: Default::default(),
                payload,
            };
            session(SessionOutboundMessage::DaemonClientsChanged(Box::new(
                changed,
            )))
        };
        wanted.into_iter().map(message).collect()
    }

    pub(super) fn settings(&self, daemon: &Daemon) -> Vec<DaemonFrame> {
        let wanted = self.followers(Event::StatusDaemonConfigChanged);
        let told = wanted.into_iter();
        told.filter_map(|id| settings::changed(&daemon.settings, id))
            .collect()
    }

    pub(super) fn providers(&self, offer: &Offer) -> Vec<DaemonFrame> {
        let wanted = self.followers(Event::ProvidersSnapshotUpdate).into_iter();
        let changed = |id| provider_requests::changed(offer, self.form, id);
        wanted.map(changed).map(session).collect()
    }

    pub(super) fn password(&self, daemon: &Daemon) -> Vec<DaemonFrame> {
        let wanted = self.followers(Event::StatusServerInfo).into_iter();
        wanted
            .map(|id| server_info::message(daemon, &self.session, id))
            .collect()
    }
}
