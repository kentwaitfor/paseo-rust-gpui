//! Forking a chat: a new agent goes on from it in a tab of its own.

use gpui::{Context, Entity, Window};
use jiff::Timestamp;
use paseo_attachments::Item;
use paseo_chat_view::{ChatView, TurnEnd};
use paseo_client::creation::Boundary;
use paseo_composer::new_draft;
use paseo_protocol::AgentAttachmentText;
use paseo_ui::storage::storage;
use paseo_ui::toast::{self, Toast};
use paseo_workspaces::{DraftSetup, HostId, WorkspaceKey};

use crate::last;
use crate::screens::Screens;

const HOMELESS: &str = "This agent is not in a workspace.";
const FAILED: &str = "Failed to fork chat";

impl Screens {
    pub(crate) fn fork(
        &self,
        agent: &str,
        chat: &Entity<ChatView>,
        turn: &TurnEnd,
        boundary: &Boundary,
        window: &Window,
        cx: &Context<Self>,
    ) {
        let agent = self.agent(agent).zip(self.told.host.clone());
        let ready = agent.and_then(|(agent, host)| {
            let id = agent
                .said
                .workspace_id
                .clone()
                .filter(|id| !id.is_empty())?;
            let workspace = WorkspaceKey {
                host: HostId(host),
                id,
            };
            let asked = self.daemon.fork_context(&agent.said.id, boundary.clone());
            Some((workspace, DraftSetup::of(agent), asked))
        });
        let (chat, turn) = (chat.downgrade(), turn.clone());
        cx.spawn_in(window, async move |screens, cx| {
            let result = match ready {
                Some((workspace, setup, asked)) => match asked.await {
                    Ok(said) => Ok((workspace, setup, said)),
                    Err(why) => Err(why.to_string()),
                },
                None => Err(HOMELESS.into()),
            };
            // The app may be closing, and the chat may be gone.
            let _ = screens.update_in(cx, |screens, window, cx| {
                let _ = chat.update(cx, |chat, cx| chat.forked(&turn, window, cx));
                match result {
                    Ok((workspace, setup, said)) => {
                        screens.go_on_from(workspace, setup, said, window, cx);
                    }
                    Err(why) => {
                        let why = if why.is_empty() { FAILED.into() } else { why };
                        toast::show(Toast::error(why), cx);
                    }
                }
            });
        })
        .detach();
    }

    /// Opens a tab for an agent that gets to know what was said.
    fn go_on_from(
        &mut self,
        workspace: WorkspaceKey,
        setup: Option<DraftSetup>,
        said: AgentAttachmentText,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let draft = new_draft(Timestamp::now().as_duration().unsigned_abs());
        if self.selected.as_ref() != Some(&workspace) {
            last::write(&*storage(cx), &workspace);
            self.open_workspace(workspace, cx);
        }
        if let Some(tabs) = self.open_tabs() {
            tabs.go_to_new(&draft, setup);
        }
        self.show(window, cx);
        if let Some(own) = self.new_agents.box_of(&draft).cloned() {
            own.update(cx, |own, cx| own.add(vec![Item::Chat(said)], cx));
        }
    }
}
