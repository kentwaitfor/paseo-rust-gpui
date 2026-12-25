//! How far the making of an agent or a workspace came.

use paseo_protocol::{CreationSnapshot, CreationSnapshotKind, DaemonFrame};

use super::Outbox;
use crate::connections::agent_requests;
use crate::connections::server_info::session;

impl Outbox {
    pub fn follow_creation(&self, subscription: String, kind: CreationSnapshotKind, key: String) {
        self.wanted().creations.push((subscription, kind, key));
    }

    pub(super) fn creation(&self, at: &CreationSnapshot) -> Vec<DaemonFrame> {
        let wanted = self.wanted();
        let creations = wanted.creations.iter();
        let followers =
            creations.filter(|(_, kind, key)| (*kind, key) == (at.kind, &at.idempotency_key));
        let message = |(id, ..): &(String, _, _)| {
            session(agent_requests::creation_update(
                at.clone(),
                Some(id.clone()),
            ))
        };
        followers.map(message).collect()
    }
}
