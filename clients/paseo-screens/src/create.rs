//! Makes the workspace that the user has set up on the page for one, perhaps with its first agent.

use gpui::{App, Context, Window};
use paseo_attachments::{Item, split};
use paseo_client::creation::{NewAgent, NewWorkspace};
use paseo_client::prompts::Draft;
use paseo_composer::LastUsed;
use paseo_protocol::{CreationSnapshotWorkspace, WorkspaceCreateRequestSource as Source};
use paseo_ui::storage::storage;
use paseo_ui::toast::{self, Toast};
use paseo_workspaces::new_workspace::{At, Choice, Place, loose_source, source};
use paseo_workspaces::{HostId, Subject, WorkspaceKey};

use crate::new_agent::known;
use crate::screens::Screens;

/// A workspace that the daemon makes now.
struct Order {
    /// The client's name for it.
    draft: String,
    host: HostId,
    agent: Option<NewAgent>,
    /// What was in the box, to know later whether the user has changed it.
    written: (String, Vec<Item>),
}

impl Screens {
    /// Fails with what the user has to do first.
    pub(crate) fn create_workspace(
        &mut self,
        text: &str,
        items: Vec<Item>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Result<(), String> {
        let Some(page) = &self.page else {
            return Ok(());
        };
        let (draft, folder) = (page.draft.clone(), self.folder_of_page(page));
        let has_message = !text.is_empty() || !items.is_empty();
        let known = known(&self.told, &self.providers, &self.profiles, Some(&folder));
        let Some(new) = self.new_agents.all.get(&draft) else {
            return Ok(());
        };
        let last = &mut self.new_agents.last;
        new.form.remember(known, last);
        storage(cx).write(LastUsed::NAME, &last.write());
        if has_message && new.form.provider().is_none() {
            return Err("Select a model".into());
        }
        let own = new.own.read(cx);
        let written = (own.text(cx).to_owned(), own.items().to_vec());
        let (pictures, attachments) = split(items);
        let prompt = Draft {
            text: text.into(),
            pictures,
            attachments,
            switch: None,
        };
        let agent = has_message.then(|| new.form.agent(known, &draft, "", &folder, prompt));
        let source = self.source()?;
        let host = self.host().filter(|_| self.told.is_connected);
        let host = host.ok_or("Host is not connected")?;
        let order = Order {
            draft,
            host,
            agent,
            written,
        };
        self.place_order(order, source, window, cx);
        Ok(())
    }

    fn source(&self) -> Result<Source, String> {
        let page = self.page.as_ref().ok_or("Choose a project")?;
        let choice = self.choice(page);
        let project = match &choice {
            Choice::Project(project) => project,
            Choice::NoProject => return Ok(loose_source()),
            Choice::Nothing => return Err("Choose a project".into()),
        };
        let place = self.chosen_place(page, &choice);
        let at = match place {
            Place::Existing(path) => At::Folder(path),
            Place::Local | Place::NewWorktree if self.makes_worktree(page, &choice) => {
                let base = Self::chosen_base(page);
                let around = self.around(page.worktrees(), &choice);
                let checkout = page.setup.checkout(base.as_ref(), around);
                At::Worktree {
                    name: page.folder_name.clone(),
                    checkout: checkout.map_err(|held| held.to_string())?,
                }
            }
            Place::Local | Place::NewWorktree => At::Folder(project.folder.clone()),
        };
        Ok(source(at, project))
    }

    fn place_order(
        &mut self,
        order: Order,
        source: Source,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let new = NewWorkspace {
            draft: order.draft.clone(),
            source,
            agent: order.agent.clone(),
        };
        if let Some(page) = &mut self.page {
            page.is_pending = true;
        }
        self.ordered = Some(order.draft.clone());
        let (screens, handle) = (cx.weak_entity(), self.window);
        let (draft, written) = (order.draft.clone(), order.written.clone());
        let mut order = Some(order);
        let ready = move |workspace: CreationSnapshotWorkspace, cx: &mut App| {
            let Some(order) = order.take() else { return };
            // There may be no window any more.
            let _ = handle.update(cx, |_, window, cx| {
                screens.update(cx, |screens, cx| {
                    screens.go_into(order, &workspace, window, cx)
                })
            });
        };
        let answer = self.daemon.make_workspace(new, Box::new(ready), cx);
        cx.spawn_in(window, async move |screens, cx| {
            let result = answer.await.map_err(|why| why.to_string());
            // The app may be closing.
            let _ = screens.update_in(cx, |screens, window, cx| {
                screens.finish_order(&draft, &written, result, window, cx);
                screens.show(window, cx);
            });
        })
        .detach();
        window.blur(cx);
        self.show(window, cx);
    }

    /// The workspace is there, and its first agent starts. Whoever left the page stays where they
    /// are.
    fn go_into(
        &mut self,
        order: Order,
        workspace: &CreationSnapshotWorkspace,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let page = self.page.as_ref();
        if page.is_none_or(|page| page.draft != order.draft) {
            return;
        }
        self.ordered = None;
        let key = WorkspaceKey {
            host: order.host,
            id: workspace.id.clone(),
        };
        self.awaited = Some(key.clone());
        self.go_to(key.clone(), cx);
        if let Some(agent) = order.agent
            && let Some(own) = self.new_agents.box_of(&order.draft).cloned()
        {
            if let Some(tabs) = self.open_tabs() {
                tabs.go_to(Subject::Draft(order.draft.clone()));
                tabs.start(&order.draft, &agent.prompt.text);
            }
            self.move_new_agent(&order.draft, key, &agent, window, cx);
            self.forget_workspace_draft(cx);
            own.update(cx, |own, cx| own.hand_over(window, cx));
        }
        self.show(window, cx);
    }

    fn finish_order(
        &mut self,
        draft: &str,
        written: &(String, Vec<Item>),
        result: Result<Option<String>, String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.ordered.as_deref() != Some(draft) {
            // The user is in the workspace, where the agent has a tab.
            match result {
                Ok(Some(agent)) => self.started(draft, agent, window, cx),
                Ok(None) => {}
                Err(why) => self.did_not_start(draft, why, window, cx),
            }
            return;
        }
        self.ordered = None;
        let page = self.page.as_mut().filter(|page| page.draft == draft);
        match (result, page) {
            (Err(why), Some(page)) => {
                page.is_pending = false;
                if let Some(own) = self.new_agents.box_of(draft).cloned() {
                    own.update(cx, |own, cx| own.sent(Err(why), window, cx));
                }
            }
            // The user left, and what they wrote waits on the page.
            (Err(why), None) => {
                toast::show(Toast::error(why), cx);
            }
            (Ok(_), _) => self.clear_written(written, window, cx),
        }
    }

    /// The user is elsewhere, so what was sent only goes if nothing else is written by now.
    fn clear_written(
        &mut self,
        (text, items): &(String, Vec<Item>),
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let page = self.page.as_ref();
        let own = page.and_then(|page| self.new_agents.box_of(&page.draft));
        if let Some(own) = own.cloned() {
            own.update(cx, |own, cx| {
                if own.text(cx) == text && own.items() == items {
                    own.put_back("", vec![], window, cx);
                }
            });
        } else if self.has_workspace_draft(text) {
            self.forget_workspace_draft(cx);
        }
    }
}
