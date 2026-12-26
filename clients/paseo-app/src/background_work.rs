//! What the agents that the user looks at run in the background.

use gpui::{App, Task, WeakEntity, Window};
use paseo_client::background_work::Wish;

use paseo_screens::{BackgroundWork, Screens};
use paseo_workspaces::AgentId;

use crate::daemon::{Connected, Shared};

impl BackgroundWork for Shared {
    fn act_on_background_work(&self, agent: &AgentId, wish: Wish) {
        self.client.act_on_background_work(agent.as_str(), wish);
    }
}

/// Shows it from now on, until the task is dropped.
pub(crate) fn follow(
    own: &Connected,
    screens: &WeakEntity<Screens>,
    window: &Window,
    cx: &App,
) -> Task<()> {
    let (mut work, screens) = (own.client.background_work(), screens.clone());
    let host = own.host.clone();
    window.spawn(cx, async move |cx| {
        while let Some(shown) = work.changed().await {
            // There may be no window any more.
            let _ = screens.update_in(cx, |screens, window, cx| {
                screens.follow_background_work(&host, shown, window, cx);
            });
        }
    })
}
