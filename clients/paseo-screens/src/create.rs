//! Makes the workspace that the user has set up on the page for one, perhaps with its first agent.

use gpui::{App, Context, Window};
use paseo_attachments::{Item, split};
use paseo_client::creation::{NewAgent, NewWorkspace};
use paseo_client::prompts::Draft;
use paseo_composer::{For, LastUsed};
use paseo_protocol::{CreationSnapshotWorkspace, WorkspaceCreateRequestSource as Source};
use paseo_ui::storage::storage;
use paseo_ui::toast::{self, Toast};
use paseo_workspaces::new_workspace::{At, Choice, Place, Target, loose_source, moved, source};
use paseo_workspaces::{DraftSetup, HostId, WorkspaceKey};

use crate::new_agent::{known, path_of};
use crate::new_workspace::{Forked, Origin};
use crate::screens::Screens;

/// A workspace that the daemon makes now.
struct Order {
    origin: Origin,
    forked: Option<Forked>,
    host: HostId,
    agent: Option<NewAgent>,
    /// What was in the box, to know later whether the user has changed it.
    written: Written,
}

type Written = (String, Vec<Item>);

impl Screens {
    /// Whether the daemon makes one now from what was written there.
    pub(crate) fn is_ordered(&self, whom: For<'_>) -> bool {
        self.ordered.iter().any(|origin| origin.whom() == whom)
    }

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
        let origin = page.origin.clone();
        let (draft, forked) = (&origin.draft, page.forked.clone());
        let folder = self.folder_of_new(draft);
        self.keep_target(&Target::Chat, cx);
        let has_message = !text.is_empty() || !items.is_empty();
        let host = self.host();
        let known = known(&self.hosts, &self.providers, host.as_ref(), folder.as_ref());
        let Some(new) = self.new_agents.all.get(draft) else {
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
        let agent = has_message.then(|| {
            new.form
                .agent(known, draft, "", path_of(folder.as_ref()), prompt)
        });
        let source = self.source()?;
        let host = self.host().filter(|_| self.told().is_connected);
        let host = host.ok_or("Host is not connected")?;
        let order = Order {
            origin,
            forked,
            host,
            agent,
            written,
        };
        self.place_order(order, source, window, cx);
        Ok(())
    }

    pub(crate) fn source(&self) -> Result<Source, String> {
        let page = self.page.as_ref().ok_or("Choose a project")?;
        let choice = self.choice(page);
        let project = match &choice {
            Choice::Project(project) => project,
            Choice::Gone(_) => return Err("Choose a host for this project".into()),
            Choice::NoProject => return Ok(loose_source()),
            Choice::Nothing if self.told().adds_loose_workspaces => {
                return Err("Choose a project".into());
            }
            Choice::Nothing => {
                let why = "Update the host to start a workspace with no project.";
                return Err(why.into());
            }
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
        let Some(daemon) = self.hosts.daemon(&order.host).cloned() else {
            return;
        };
        let new = NewWorkspace {
            draft: order.origin.draft.clone(),
            source,
            agent: order.agent.clone(),
            about: String::new(),
        };
        if let Some(page) = &mut self.page {
            page.is_pending = true;
        }
        self.ordered.push(order.origin.clone());
        let (screens, handle) = (cx.weak_entity(), self.window);
        let (origin, written) = (order.origin.clone(), order.written.clone());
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
        let answer = daemon.make_workspace(new, Box::new(ready), cx);
        cx.spawn_in(window, async move |screens, cx| {
            let result = answer.await.map_err(|why| why.to_string());
            // The app may be closing.
            let _ = screens.update_in(cx, |screens, window, cx| {
                screens.finish_order(&origin, &written, result, window, cx);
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
        if page.is_none_or(|page| page.origin != order.origin) {
            return;
        }
        self.ordered.retain(|origin| *origin != order.origin);
        let draft = &order.origin.draft;
        let key = WorkspaceKey {
            host: order.host,
            id: workspace.id.clone(),
        };
        self.awaited = Some(key.clone());
        self.go_to(key.clone(), cx);
        if let Some(agent) = order.agent
            && let Some(own) = self.new_agents.box_of(draft).cloned()
        {
            if let Some(tabs) = self.open_tabs() {
                let forked = order.forked.as_ref();
                let setup = forked.map(|forked| setup_in(workspace, forked, &agent));
                tabs.go_to_new(draft, setup);
                tabs.start(draft, &agent.prompt.text);
            }
            self.move_new_agent(draft, key, &agent, window, cx);
            self.forget_workspace_draft(order.origin.whom(), cx);
            own.update(cx, |own, cx| own.hand_over(window, cx));
        }
        self.show(window, cx);
    }

    fn finish_order(
        &mut self,
        origin: &Origin,
        written: &Written,
        result: Result<Option<String>, String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let draft = &origin.draft;
        if !self.ordered.contains(origin) {
            // The user is in the workspace, where the agent has a tab.
            match result {
                Ok(Some(agent)) => self.started(draft, agent, window, cx),
                Ok(None) => {}
                Err(why) => self.did_not_start(draft, why, window, cx),
            }
            return;
        }
        self.ordered.retain(|other| other != origin);
        let page = self.page.as_mut().filter(|page| page.origin == *origin);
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
            (Ok(_), _) => self.clear_written(origin.whom(), written, window, cx),
        }
    }

    /// The user is elsewhere, so what was sent only goes if nothing else is written by now.
    fn clear_written(
        &mut self,
        whom: For<'_>,
        (text, items): &Written,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let page = self.page.as_ref().map(|page| &page.origin);
        let page = page.filter(|page| page.whom() == whom);
        let own = page.and_then(|page| self.new_agents.box_of(&page.draft));
        if let Some(own) = own.cloned() {
            own.update(cx, |own, cx| {
                if own.text(cx) == text && own.items() == items {
                    own.put_back("", vec![], window, cx);
                }
            });
        } else if self.has_workspace_draft(whom, text, cx) {
            self.forget_workspace_draft(whom, cx);
        }
    }
}

/// With what an agent goes on if it does not start at once: as the user set it up, in the same folder
/// as the agent before.
fn setup_in(
    workspace: &CreationSnapshotWorkspace,
    forked: &Forked,
    agent: &NewAgent,
) -> DraftSetup {
    let own = workspace.workspace_directory.as_deref();
    let folder = own.or(workspace.project_root_path.as_deref());
    let options = agent.options.clone().into_iter();
    DraftSetup {
        provider: agent.provider.clone(),
        folder: moved(
            &forked.setup.folder,
            forked.source.as_deref(),
            folder.unwrap_or_default(),
        ),
        mode: agent.mode.clone(),
        model: agent.model.clone(),
        thinking: agent.thinking.clone(),
        options: options.collect(),
        system_prompt: agent.system_prompt.clone(),
    }
}
