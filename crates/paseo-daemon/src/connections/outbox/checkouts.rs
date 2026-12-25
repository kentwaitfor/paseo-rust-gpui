//! News about repositories, for clients that want to hear of all of them.

use paseo_protocol::{
    CheckoutStatusRequest, CheckoutStatusResponsePayload as Status, CheckoutStatusUpdate,
    CheckoutStatusUpdatePayload, CheckoutStatusUpdatePayloadMain as Main,
    CheckoutStatusUpdatePayloadMore, DaemonFrame, SessionEventSubscription as Event,
    SessionOutboundMessage,
};

use super::Outbox;
use crate::code_hosts::Said;
use crate::connections::Daemon;
use crate::connections::requests::{describe_pull_request, status_of};
use crate::connections::server_info::session;

impl Outbox {
    pub(super) fn checkout(&self, folder: &str, daemon: &Daemon) -> Vec<DaemonFrame> {
        let subscriptions = self.followers(Event::CheckoutStatusUpdate);
        if subscriptions.is_empty() {
            return vec![];
        }
        let report = daemon.workspaces.state_of(folder);
        let hosts = &daemon.code_hosts;
        let (said, web) = match &report {
            Some(report) => (hosts.known(folder, report), hosts.shown(folder, report).1),
            None => (Some(Said::none()), None),
        };
        let request = CheckoutStatusRequest {
            r#type: Default::default(),
            cwd: folder.into(),
            request_id: format!("subscription:{folder}"),
        };
        // While nobody asked the code host, or it has not answered yet, there is nothing to say.
        let id = request.request_id.clone();
        let pr_status = said.map(|said| describe_pull_request(folder.into(), id, said));
        let main = match status_of(report, web, request) {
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
