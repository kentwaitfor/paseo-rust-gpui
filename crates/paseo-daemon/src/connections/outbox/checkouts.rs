//! News about repositories, for clients that want to hear of all of them.

use paseo_protocol::{
    CheckoutPrStatusResponsePayload, CheckoutStatusRequest,
    CheckoutStatusResponsePayload as Status, CheckoutStatusUpdate, CheckoutStatusUpdatePayload,
    CheckoutStatusUpdatePayloadMain as Main, CheckoutStatusUpdatePayloadMore, DaemonFrame,
    SessionEventSubscription as Event, SessionOutboundMessage,
};
use serde_json::json;

use super::Outbox;
use crate::connections::Daemon;
use crate::connections::requests::status_of;
use crate::connections::server_info::session;

impl Outbox {
    pub(super) fn checkout(&self, folder: &str, daemon: &Daemon) -> Vec<DaemonFrame> {
        let subscriptions = self.followers(Event::CheckoutStatusUpdate);
        if subscriptions.is_empty() {
            return vec![];
        }
        let report = daemon.workspaces.state_of(folder);
        // The daemon cannot ask code hosts yet, so it says nothing about a repository that has one.
        let has_remote = report
            .as_ref()
            .is_some_and(|report| report.remote.is_some());
        let request = CheckoutStatusRequest {
            r#type: Default::default(),
            cwd: folder.into(),
            request_id: format!("subscription:{folder}"),
        };
        let no_host = CheckoutPrStatusResponsePayload {
            cwd: folder.into(),
            status: None,
            github_features_enabled: false,
            auth_state: Some(json!("no_remote")),
            forge: None,
            error: None,
            request_id: request.request_id.clone(),
        };
        let pr_status = (!has_remote).then_some(no_host);
        let main = match status_of(report, request) {
            Status::Option(none) => Main::Option(none),
            Status::Option_(status) => Main::Option_(status),
            Status::Option__(status) => Main::Option__(status),
        };
        let message = |subscription_id| {
            let payload = CheckoutStatusUpdatePayload {
                main: main.clone(),
                more: CheckoutStatusUpdatePayloadMore {
                    subscription_id,
                    pr_status: pr_status.clone(),
                },
            };
            let update = CheckoutStatusUpdate {
                r#type: Default::default(),
                payload,
            };
            session(SessionOutboundMessage::CheckoutStatusUpdate(Box::new(
                update,
            )))
        };
        subscriptions.into_iter().map(message).collect()
    }
}
