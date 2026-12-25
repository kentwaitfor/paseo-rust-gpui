//! How far the setup of a new worktree came.

use paseo_protocol::{DaemonFrame, SessionEventSubscription as Event};

use super::Outbox;
use crate::connections::server_info::session;
use crate::connections::setup_requests;
use crate::setups::SetupNews;

/// The setup of one workspace that a client follows.
pub struct WantedSetup {
    pub subscription: String,
    workspace: String,
    /// The number of the last news that it has.
    told: u64,
}

impl Outbox {
    pub fn follow_setup(&self, subscription: String, workspace: String, told: u64) {
        self.wanted().setups.push(WantedSetup {
            subscription,
            workspace,
            told,
        });
    }

    pub(super) fn setup(&self, news: &SetupNews) -> Vec<DaemonFrame> {
        // Clients that can follow one setup only hear about those.
        let mut followers = match self.form.setups {
            true => vec![],
            false => self.followers(Event::WorkspaceSetupProgress),
        };
        for wanted in &mut self.wanted().setups {
            if wanted.workspace == news.workspace && wanted.told < news.number {
                wanted.told = news.number;
                followers.push(Some(wanted.subscription.clone()));
            }
        }
        let messages = setup_requests::progress(news, self.form, followers);
        messages.into_iter().map(session).collect()
    }
}
