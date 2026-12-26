//! What the agent that the user looks at runs in the background.

use paseo_client::background_work::{Shown, Wish};
use tokio::sync::watch;

use crate::client::Client;

impl Client {
    /// What the followed agent runs in the background.
    pub fn background_work(&self) -> FollowedBackgroundWork {
        FollowedBackgroundWork {
            shown: self.background_work.clone(),
        }
    }

    /// Keeps what this agent runs up to date from now on, over all connections to come, and that of
    /// no other. What is known of the one before is gone.
    pub fn follow_background_work(&self, agent: Option<&str>) {
        let agent = agent.map(ToOwned::to_owned);
        self.with_background_work(move |work, connection, now| {
            work.follow(now, connection, agent.as_deref());
        });
    }

    /// Does what the user wants with the work of the followed agent. What comes of it shows there.
    pub fn act_on_background_work(&self, wish: Wish) {
        self.with_background_work(move |work, connection, now| work.act(now, connection, wish));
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
