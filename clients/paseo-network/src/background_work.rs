//! What the agents that the user looks at run in the background.

use std::collections::BTreeSet;

use paseo_client::background_work::{Shown, Wish};
use tokio::sync::watch;

use crate::client::Client;

impl Client {
    /// What the followed agents run in the background.
    pub fn background_work(&self) -> FollowedBackgroundWork {
        FollowedBackgroundWork {
            shown: self.background_work.clone(),
        }
    }

    /// Keeps what these agents run up to date from now on, over all connections to come, and that of
    /// no others. What is known of those that are left out is gone.
    pub fn follow_background_work(&self, agents: BTreeSet<String>) {
        self.with_background_work(move |work, connection, now| {
            work.follow(now, connection, &agents);
        });
    }

    /// Does what the user wants with the work of a followed agent. What comes of it shows there.
    pub fn act_on_background_work(&self, agent: &str, wish: Wish) {
        let agent = agent.to_owned();
        self.with_background_work(move |work, connection, now| {
            work.act(now, connection, &agent, wish);
        });
    }
}

pub struct FollowedBackgroundWork {
    shown: watch::Receiver<Shown>,
}

impl FollowedBackgroundWork {
    pub fn shown(&self) -> Shown {
        self.shown.borrow().clone()
    }

    /// Waits until something else is to see. `None` if the client is closed.
    pub async fn changed(&mut self) -> Option<Shown> {
        self.shown.changed().await.ok()?;
        Some(self.shown.borrow_and_update().clone())
    }
}
