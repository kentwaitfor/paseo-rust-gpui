//! Forking a chat: a new agent goes on from it, in a tab of its own or in a new workspace.

use gpui::{Context, Entity, Window};
use jiff::Timestamp;
use paseo_attachments::Item;
use paseo_chat_view::{ChatView, ForkWish, Target};
use paseo_client::directory::Agent;
use paseo_composer::new_draft;
use paseo_protocol::AgentAttachmentText;
use paseo_ui::storage::storage;
use paseo_ui::toast::{self, Toast};
use paseo_workspaces::{AgentKey, DraftSetup, HostId, WorkspaceKey};

use crate::last;
use crate::screens::Screens;

const HOMELESS: &str = "This agent is not in a workspace.";
const FAILED: &str = "Failed to fork chat";

fn workspace_of(host: &HostId, agent: &Agent) -> Option<WorkspaceKey> {
    let id = agent.said.workspace_id.clone();
    Some(WorkspaceKey {
        host: host.clone(),
        id: id.filter(|id| !id.is_empty())?,
    })
}

impl Screens {
    pub(crate) fn fork(
        &self,
        agent: &AgentKey,
        chat: &Entity<ChatView>,
        wish: ForkWish,
        window: &Window,
        cx: &Context<Self>,
    ) {
        let (own, agent) = (agent, self.agent(agent).cloned());
        let key = agent.as_ref();
        let key = key.and_then(|agent| workspace_of(own.host(), agent));
        let is_homeless = wish.target == Target::Tab && key.is_none();
        let ready = agent.filter(|_| !is_homeless);
        let ready = ready.zip(self.hosts.daemon_of(own));
        let ready = ready.map(|(agent, (daemon, id))| {
            let asked = daemon.fork_context(id, wish.boundary);
            (agent, asked)
        });
        let (chat, turn) = (chat.downgrade(), wish.turn);
        let host = own.host().clone();
        cx.spawn_in(window, async move |screens, cx| {
            let result = match ready {
                Some((agent, asked)) => match asked.await {
                    Ok(said) => Ok((agent, said)),
                    Err(why) => Err(why.to_string()),
                },
                None => Err(HOMELESS.into()),
            };
            // The app may be closing, and the chat may be gone.
            let _ = screens.update_in(cx, |screens, window, cx| {
                let _ = chat.update(cx, |chat, cx| chat.forked(&turn, window, cx));
                match (result, key.filter(|_| wish.target == Target::Tab)) {
                    (Ok((agent, said)), Some(workspace)) => {
                        let setup = DraftSetup::of(&agent);
                        screens.go_on_from(workspace, setup, said, window, cx);
                    }
                    (Ok((agent, said)), None) => {
                        screens.fork_to_workspace(&host, &agent, said, window, cx);
                    }
                    (Err(why), _) => {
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
