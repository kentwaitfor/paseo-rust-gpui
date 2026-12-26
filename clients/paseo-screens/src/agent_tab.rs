//! What the menu of an agent's tab does.

use gpui::prelude::*;
use gpui::{App, Context, Window};
use paseo_client::resume::NoCommand;
use paseo_ui::rename::Rename;
use paseo_ui::toast::{self, Toast};
use paseo_workspaces::{AgentId, AgentKey};

use crate::archiving::DIVERGED;
use crate::daemon::History;
use crate::names;
use crate::screens::Screens;
use crate::terminals::{MOST_LETTERS, copy};

const HOST_IS_AWAY: &str = "Host is not connected";

impl Screens {
    /// The agent of a tab in the open workspace.
    fn agent_of_tab(&self, id: &str) -> Option<AgentKey> {
        Some(self.selected.as_ref()?.agent(id))
    }

    pub(crate) fn rename_agent(&self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        let agent = self.agent_of_tab(id).and_then(|key| self.agent(&key));
        let now = agent.and_then(|agent| agent.said.title.clone());
        let Some(daemon) = self.daemon_here().cloned() else {
            return;
        };
        let own = AgentId::new(id);
        let save = Box::new(move |title: String, cx: &mut App| {
            let answer = daemon.rename_agent(&own, title.trim());
            cx.spawn(async move |_| answer.await.map_err(|why| why.to_string()))
        });
        let name = names::rename_agent(id);
        let rename = cx.new(|cx| {
            let (title, now) = ("Rename agent", now.unwrap_or_default());
            Rename::new(name.clone(), title, now, MOST_LETTERS, save, window, cx)
        });
        // Without the shell there is nothing left to show it in.
        let _ = self
            .shell
            .update(cx, |shell, cx| shell.open_sheet(name, rename, window, cx));
    }

    pub(crate) fn copy_resume_command(&self, id: &str, cx: &mut App) {
        let agent = self.agent_of_tab(id).and_then(|key| self.agent(&key));
        let agent = agent.zip(self.daemon_here());
        let agent = agent.ok_or(NoCommand::NoSession);
        match agent.and_then(|(agent, daemon)| daemon.resume_command(&agent.said)) {
            Ok(command) => copy(&command, "resume command", cx),
            Err(why) => {
                toast::show(Toast::error(why.text()), cx);
            }
        }
    }

    /// Starts the agent's program again, so that it finds new skills and tools, or another sign-in.
    pub(crate) fn reload_agent(&self, id: &str, cx: &mut Context<Self>) {
        let daemon = self.daemon_here().filter(|_| self.told().is_connected);
        let Some(daemon) = daemon else {
            toast::show(Toast::error(HOST_IS_AWAY), cx);
            return;
        };
        toast::show(Toast::new("Reloading agent...").stays_on(), cx);
        let answer = daemon.reload(&AgentId::new(id));
        cx.spawn(async move |_, cx| {
            let toast = match answer.await {
                Ok(History::Same) => Toast::success("Reloaded agent"),
                Ok(History::Diverged) => Toast::warning(DIVERGED),
                Err(why) => Toast::error(why.to_string()),
            };
            cx.update(|cx| toast::show(toast, cx));
        })
        .detach();
    }
}
