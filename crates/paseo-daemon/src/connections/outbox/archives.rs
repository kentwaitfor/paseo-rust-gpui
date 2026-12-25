//! News about what was put away, for clients that keep a copy of it.

use paseo_protocol::DaemonFrame;

use super::Outbox;
use crate::connections::Daemon;
use crate::connections::lists::HeadOf;
use crate::connections::server_info::session;
use crate::updates::Update;

pub struct WantedHead {
    pub(super) subscription: String,
    of: HeadOf,
    /// The number of the last change that the client heard about.
    told: u64,
}

impl Outbox {
    pub fn follow_head(&self, subscription: String, of: HeadOf, told: u64) {
        self.wanted().heads.push(WantedHead {
            subscription,
            of,
            told,
        });
    }

    pub(super) async fn archived(&self, update: &Update, daemon: &Daemon) -> Vec<DaemonFrame> {
        let followed: Vec<_> = {
            let wanted = self.wanted();
            let heads = wanted.heads.iter();
            heads
                .map(|head| (head.subscription.clone(), head.of.clone(), head.told))
                .collect()
        };
        let mut messages = vec![];
        for (subscription, of, told) in followed {
            if !daemon.lists.changes(daemon, &of, update).await {
                continue;
            }
            let news = daemon.lists.head_news(daemon, &of, told, &subscription);
            let Some((last, message)) = news.await else {
                continue;
            };
            let mut wanted = self.wanted();
            let mut heads = wanted.heads.iter_mut();
            if let Some(head) = heads.find(|head| head.subscription == subscription) {
                head.told = last;
            }
            messages.push(session(message));
        }
        messages
    }
}
