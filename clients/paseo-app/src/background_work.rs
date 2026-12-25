//! What the agent that the user looks at runs in the background.

use gpui::{App, Task, WeakEntity, Window};
use paseo_client::background_work::Wish;
use paseo_network::Client;
use paseo_screens::{BackgroundWork, Screens};

use crate::daemon::Shared;

impl BackgroundWork for Shared {
    fn act_on_background_work(&self, wish: Wish) {
        self.client.act_on_background_work(wish);
    }
}

/// Shows it from now on, until the task is dropped.
pub(crate) fn follow(
    client: &Client,
    screens: &WeakEntity<Screens>,
    window: &Window,
    cx: &App,
) -> Task<()> {
    let (mut work, screens) = (client.background_work(), screens.clone());
    window.spawn(cx, async move |cx| {
        while let Some(shown) = work.changed().await {
            // There may be no window any more.
            let _ = screens.update_in(cx, |screens, window, cx| {
                screens.follow_background_work(shown, window, cx);
            });
        }
    })
}
