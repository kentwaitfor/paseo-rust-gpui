//! What an agent runs in the background, above its message box.

use gpui::{Context, Window};
use paseo_client::background_work::{Shown, Wish};
use paseo_workspaces::{AgentId, AgentKey, HostId, State};
use paseo_workspaces_view::Background;

use crate::screens::Screens;

/// What this needs of a daemon. The work of the agents that the user looks at comes to
/// [`Screens::follow_background_work`].
pub trait BackgroundWork {
    /// Does something with the work of that agent. What comes of it shows there.
    fn act_on_background_work(&self, agent: &AgentId, wish: Wish);
}

impl Screens {
    /// Takes over what the agents that are to see run in the background.
    pub fn follow_background_work(
        &mut self,
        host: &HostId,
        shown: Shown,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(own) = self.hosts.at_mut(host) {
            own.background = shown;
        }
        self.show_tracks(window, cx);
    }

    /// `None` if there is nothing.
    pub(crate) fn background(&self, agent: &AgentKey) -> Option<Background> {
        let said = self.agent(agent);
        let own = self.hosts.at(agent.host())?;
        let work = own.background.get(agent.id().as_str());
        let summary = said.and_then(|agent| agent.said.background_work.as_ref());
        let count = work.count(summary);
        (count > 0).then(|| Background {
            state: said.and_then(State::of_work),
            count,
            progress: work.progress,
            rows: work.rows(),
        })
    }
}
