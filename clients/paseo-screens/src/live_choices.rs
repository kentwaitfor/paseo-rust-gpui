//! What the user chooses for the agent of a chat, which also counts for the next new agent.

use gpui::{Context, Window};
use paseo_client::directory::Choice;
use paseo_composer::LastUsed;
use paseo_ui::storage::storage;
use paseo_ui::toast::{self, Toast};

use crate::boxes::toast_of;
use crate::screens::Screens;

impl Screens {
    /// The user's own choice. As in Paseo, a model counts for others once the daemon took it, and
    /// everything else at once.
    pub(crate) fn choose_and_keep(
        &mut self,
        agent: &str,
        choice: Choice,
        window: &Window,
        cx: &mut Context<Self>,
    ) {
        if !matches!(choice, Choice::Model(_)) {
            self.keep_choice(agent, &choice, cx);
            self.choose(agent, choice, window, cx);
            return;
        }
        let answer = self.daemon.choose(agent, choice.clone());
        let agent = agent.to_owned();
        cx.spawn_in(window, async move |screens, cx| {
            let result = answer.await;
            // The app may be closing.
            let _ = screens.update(cx, |screens, cx| match result {
                Ok(notice) => {
                    screens.keep_choice(&agent, &choice, cx);
                    if let Some(notice) = notice {
                        toast::show(toast_of(notice), cx);
                    }
                }
                Err(why) => {
                    toast::show(Toast::error(why.to_string()), cx);
                }
            });
        })
        .detach();
    }

    fn keep_choice(&mut self, agent: &str, choice: &Choice, cx: &mut Context<Self>) {
        let directory = &self.told.directory;
        let Some(agent) = directory.agents.get(agent) else {
            return;
        };
        let last = &mut self.new_agents.last;
        last.choose_for(&directory.wanted.of(&agent.said), choice);
        storage(cx).write(LastUsed::NAME, &last.write());
    }
}
