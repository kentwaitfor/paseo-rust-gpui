//! Files of the workspace that go with a message: dragged into a chat, or sent there from a menu.

use gpui::{Context, Entity, Window};
use paseo_attachments::{Basket, Item, WorkspaceFile};
use paseo_composer::For;
use paseo_composer_view::MessageBox;
use paseo_ui::file_drag::{DraggedFile, Origin};
use paseo_workspaces::{AgentId, AgentKey, PanedTabs, Subject, Tabs, WorkspaceKey};

use crate::boxes::Writes;
use crate::screens::Screens;

pub(crate) fn origin(workspace: &WorkspaceKey) -> Origin {
    Origin(workspace.to_string().into())
}

impl Screens {
    /// Whether a file could go to a chat now.
    pub(crate) fn has_near_chat(&self) -> bool {
        let tabs = self.shown_tabs().map(Tabs::paned);
        tabs.and_then(PanedTabs::near_chat).is_some()
    }

    /// As in Paseo, nothing is said about a file of another workspace.
    pub(crate) fn take_dropped_file(
        &self,
        own: &Entity<MessageBox>,
        dropped: &DraggedFile,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let here = self.selected.as_ref().filter(|_| self.page.is_none());
        let is_from_here = here.is_some_and(|key| origin(key) == dropped.origin);
        let file = WorkspaceFile::new(&dropped.path).filter(|_| is_from_here);
        if let Some(file) = file {
            own.update(cx, |own, cx| {
                own.add(vec![Item::WorkspaceFile(file)], cx);
                own.focus(window, cx);
            });
        }
    }

    /// Adds a file to the message of the chat that is near, and goes there.
    pub(crate) fn add_to_chat(&mut self, key: &WorkspaceKey, path: &str, cx: &mut Context<Self>) {
        let chat = self.shown_tabs().map(Tabs::paned);
        let chat = chat.and_then(PanedTabs::near_chat).cloned();
        let Some((chat, file)) = chat.zip(WorkspaceFile::new(path)) else {
            return;
        };
        let file = Item::WorkspaceFile(file);
        let (writes, own, whom) = match &chat {
            Subject::Agent(id) => {
                let agent: AgentKey = key.beside(AgentId::new(&**id));
                let own = self.boxes.of(&agent).cloned();
                (Writes::To(agent), own, For::Agent(id))
            }
            Subject::Draft(id) => {
                let own = self.new_agents.box_of(id).cloned();
                (Writes::First(id.clone()), own, For::New(id))
            }
            _ => return,
        };
        match own {
            Some(own) => own.update(cx, |own, cx| own.add(vec![file], cx)),
            // The box takes it over when it comes.
            None => self.change_draft(
                &key.host.0,
                whom,
                |items| {
                    let mut basket = Basket::new(items);
                    basket.add([file]);
                    basket.replace(vec![])
                },
                cx,
            ),
        }
        self.greet_again(&writes);
        if let Some(tabs) = self.open_tabs() {
            tabs.go_to(chat);
        }
        // Without the shell there is nothing left that is covered.
        let _ = self.shell.update(cx, |shell, cx| shell.uncover(cx));
        self.show_soon(cx);
    }
}
