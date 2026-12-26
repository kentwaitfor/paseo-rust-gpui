//! The tabs for agents that are not there yet. The first message that the user sends in one starts
//! the agent, which then takes over the tab.

use std::collections::{BTreeMap, BTreeSet};
use std::mem;
use std::rc::Rc;
use std::sync::Arc;

use gpui::prelude::*;
use gpui::{AnyElement, Context, Entity, Subscription, Window, div};
use jiff::Timestamp;
use paseo_attachments::{Item, split};
use paseo_chat_view::{ChatView, Sides};
use paseo_client::chat::{Row, Time};
use paseo_client::chats::OpenChat;
use paseo_client::creation::NewAgent;
use paseo_client::prompts::Draft;
use paseo_client::providers::Catalog;
use paseo_composer::{For, Form, Known, LastUsed, Setup, Start, new_draft};
use paseo_composer_view::{BoxEvent, Feed, MessageBox, ProfileAct, Purpose};
use paseo_ui::storage::{Storage, storage};
use paseo_workspaces::{DraftSetup, Folder, FolderKey, HostId, OnHost, Subject, WorkspaceKey};

use crate::attach::FAILED_TO_PASTE;
use crate::boxes::{Writes, dock};
use crate::hosts::Hosts;
use crate::new_workspace::{Origin, Page};
use crate::parts::parts_of;

use crate::screens::Screens;

pub(crate) struct NewAgents {
    /// By the client's names for them.
    pub(crate) all: BTreeMap<String, Planned>,
    pub(crate) last: LastUsed,
}

/// An agent that the user is about to start.
pub(crate) struct Planned {
    /// `None` on the page for a new workspace, which is not there yet either.
    workspace: Option<WorkspaceKey>,
    /// The one of that page.
    page: Option<Origin>,
    pub(crate) form: Form,
    pub(crate) own: Entity<MessageBox>,
    starting: Option<Starting>,
}

/// The daemon has the first prompt, but the agent is not there yet.
struct Starting {
    /// Shows the prompt already.
    chat: Entity<ChatView>,
    _events: Subscription,
}

impl NewAgents {
    pub(crate) fn new(storage: &dyn Storage) -> Self {
        Self {
            all: BTreeMap::new(),
            last: LastUsed::read(storage.read(LastUsed::NAME).as_deref()),
        }
    }

    pub(crate) fn box_of(&self, draft: &str) -> Option<&Entity<MessageBox>> {
        self.all.get(draft).map(|new| &new.own)
    }

    /// Their boxes, each with the key of its draft.
    pub(crate) fn drafted(&self) -> impl Iterator<Item = (String, Entity<MessageBox>)> {
        self.all.iter().map(|(draft, new)| {
            let (host, whom) = whom(new.workspace.as_ref(), new.page.as_ref(), draft);
            (whom.key(host), new.own.clone())
        })
    }

    pub(crate) fn keep(&mut self, drafts: &BTreeSet<String>) {
        self.all.retain(|draft, _| drafts.contains(draft));
    }
}

fn start(setup: &DraftSetup) -> Start {
    let setup = setup.clone();
    Start {
        provider: Some(setup.provider),
        model: setup.model,
        mode: setup.mode,
        thinking: setup.thinking,
        options: setup.options.into_iter().collect(),
        system_prompt: setup.system_prompt,
    }
}

/// An empty folder stands for none, which only happens without a project.
pub(crate) fn known<'a>(
    hosts: &'a Hosts,
    providers: &'a BTreeMap<FolderKey, Catalog>,
    host: Option<&HostId>,
    folder: Option<&FolderKey>,
) -> Known<'a> {
    let own = folder.map(OnHost::host).or(host);
    let own = own.and_then(|host| hosts.at(host));
    let providers = folder.and_then(|folder| match folder.id().as_str() {
        "" => own?.profiles.providers.as_ref(),
        _ => providers.get(folder),
    });
    Known {
        is_connected: own.is_some_and(|own| own.told.is_connected),
        providers: providers.map(|all| &**all),
    }
}

/// Empty as long as it is not known.
pub(crate) fn path_of(folder: Option<&FolderKey>) -> &str {
    folder.map_or("", |folder| folder.id().as_str())
}

/// The agent whose commands the user can write in the box.
fn commanded(form: &Form, known: Known<'_>, folder: &str) -> Option<Setup> {
    let has_folder = !folder.trim().is_empty();
    form.commanded(known, folder).filter(|_| has_folder)
}

/// Under which name to keep what is written, with the daemon.
fn whom<'a>(
    workspace: Option<&'a WorkspaceKey>,
    page: Option<&'a Origin>,
    draft: &'a str,
) -> (&'a str, For<'a>) {
    let new = page.map_or(For::New(draft), Origin::whom);
    workspace.map_or(("", new), |workspace| (&workspace.host.0, For::New(draft)))
}

impl Screens {
    /// Opens a tab for one more agent in the open workspace.
    pub(crate) fn new_agent(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(tabs) = self.open_tabs() {
            let now = Timestamp::now().as_duration().unsigned_abs();
            tabs.go_to(Subject::Draft(new_draft(now)));
            self.show(window, cx);
        }
    }

    /// The first agent of a new workspace also counts, as long as its page is to see.
    pub(crate) fn shown_draft(&self) -> Option<&str> {
        if let Some(page) = &self.page {
            return Some(&page.origin.draft);
        }
        match self.shown_tab()? {
            Subject::Draft(id) => Some(id),
            _ => None,
        }
    }

    /// The page for a new workspace, if this is its first agent.
    fn page_of(&self, draft: &str) -> Option<&Page> {
        self.page.as_ref().filter(|page| page.origin.draft == draft)
    }

    fn setup_of(&self, draft: &str) -> Option<&DraftSetup> {
        if let Some(page) = self.page_of(draft) {
            return page.forked.as_ref().map(|forked| &forked.setup);
        }
        self.tabs.values().find_map(|tabs| tabs.setup(draft))
    }

    /// Where the agent will work. One that goes on from another agent works in the same folder.
    pub(crate) fn folder_of_new(&self, draft: &str) -> Option<FolderKey> {
        if let Some(page) = self.page_of(draft) {
            let folder = Folder::new(self.folder_of_page(page));
            return Some(OnHost::new(self.host()?, folder));
        }
        let mut tabs = self.tabs.iter();
        let given = tabs.find_map(|(key, tabs)| {
            let folder = &tabs.setup(draft)?.folder;
            Some(key.beside(Folder::new(&**folder)))
        });
        given.or_else(|| {
            let folder = Folder::new(self.place()?.folder);
            Some(self.selected.as_ref()?.beside(folder))
        })
    }

    /// Brings the box of one that is to see up to date.
    pub(crate) fn show_new_agent(
        &mut self,
        draft: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let page = self.page_of(draft).map(|page| page.origin.clone());
        let workspace = self.selected.clone().filter(|_| page.is_none());
        if workspace.is_none() && page.is_none() {
            return;
        }
        let (folder, start) = (self.folder_of_new(draft), self.setup_of(draft).map(start));
        let host = self.host();
        let known = known(&self.hosts, &self.providers, host.as_ref(), folder.as_ref());
        let mut there = self.new_agents.all.get_mut(draft);
        let mut form = match (&mut there, start) {
            // It comes back below.
            (Some(new), _) => mem::take(&mut new.form),
            (None, Some(start)) => Form::new(start),
            (None, None) => Form::default(),
        };
        form.follow(known, &self.new_agents.last);
        let path = path_of(folder.as_ref());
        let question = form.question(known, path);
        let commanded = commanded(&form, known, path);
        let is_connected = known.is_connected;
        let controls = form.controls(known);
        let controls = match folder.as_ref().map(OnHost::host).or(host.as_ref()) {
            Some(host) => self.with_profiles(host, controls),
            None => controls,
        };
        let is_in_command = |own: &Entity<MessageBox>| own.read(cx).is_in_command(cx);
        if let Some(setup) = &commanded
            && self.new_agents.box_of(draft).is_some_and(is_in_command)
        {
            self.follow_commands_of_new(draft, setup, false, window, cx);
        }
        let starts = |new: &Planned| new.starting.is_some();
        let is_pending = self.page_of(draft).is_some_and(|page| page.is_pending);
        let is_locked = is_pending || self.new_agents.all.get(draft).is_some_and(starts);
        let feed = Feed {
            purpose: match &page {
                Some(_) => Purpose::Create,
                None => Purpose::Send,
            },
            is_blocked: page
                .as_ref()
                .is_some_and(|page| self.is_ordered(page.whom())),
            controls: Some(controls),
            is_connected,
            offers: self.offers_of_new(folder.as_ref(), commanded.as_ref()),
            repository: self.repository(folder.as_ref()),
            // They are of a workspace, which is still to come there.
            parts: match &page {
                None => self.parts(),
                Some(_) => Rc::default(),
            },
            is_locked,
            ..Feed::default()
        };
        let own = if let Some(new) = self.new_agents.all.get_mut(draft) {
            new.form = form;
            new.own.update(cx, |own, cx| own.show(feed, cx));
            new.own.clone()
        } else {
            let (host, whom) = whom(workspace.as_ref(), page.as_ref(), draft);
            let own = self.make_box(host, whom, feed, window, cx);
            let id = draft.to_owned();
            cx.subscribe_in(&own, window, move |screens, _, event, window, cx| {
                screens.hear_new_agent(&id, event, window, cx);
            })
            .detach();
            let new = Planned {
                workspace,
                page,
                form,
                own: own.clone(),
                starting: None,
            };
            self.new_agents.all.insert(draft.into(), new);
            own
        };
        if let Some(setup) = question {
            self.ask_for_options(draft, setup, window, cx);
        }
        self.follow_repositories(cx);
        let page = self.page_of(draft);
        if page.is_none_or(|page| page.terminal_box().is_none()) {
            self.greet(Writes::First(draft.into()), &own, window, cx);
        }
    }

    fn ask_for_options(&self, draft: &str, setup: Setup, window: &Window, cx: &Context<Self>) {
        let folder = self.folder_of_new(draft);
        let daemon = folder.and_then(|folder| self.hosts.daemon(folder.host()));
        let Some(daemon) = daemon else { return };
        let answer = daemon.options(setup.clone());
        let draft = draft.to_owned();
        cx.spawn_in(window, async move |screens, cx| {
            // As in Paseo, there are no options if the daemon does not tell them.
            let Ok(available) = answer.await else { return };
            // The app may be closing.
            let _ = screens.update_in(cx, |screens, window, cx| {
                if let Some(new) = screens.new_agents.all.get_mut(&draft) {
                    new.form.told(setup, available);
                    screens.refresh_new_agent(&draft, window, cx);
                }
            });
        })
        .detach();
    }

    /// Shows what is new in its box, if that is to see.
    fn refresh_new_agent(&mut self, draft: &str, window: &mut Window, cx: &mut Context<Self>) {
        if self.seen_drafts().contains(draft) {
            self.show_new_agent(draft, window, cx);
        }
    }

    fn hear_new_agent(
        &mut self,
        draft: &str,
        event: &BoxEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(new) = self.new_agents.all.get_mut(draft) else {
            return;
        };
        let own = new.own.clone();
        match event {
            BoxEvent::Changed => {
                let (workspace, page) = (new.workspace.clone(), new.page.clone());
                let (host, whom) = whom(workspace.as_ref(), page.as_ref(), draft);
                self.keep_draft(host, whom, &own, cx);
                self.show_tabs(cx);
                self.follow_repositories(cx);
            }
            BoxEvent::OpenChanges => self.open_changes(cx),
            BoxEvent::Dropped(part) => self.drop_part(part, cx),
            BoxEvent::Attach(wanted) => {
                let host = self.folder_of_new(draft).map(|folder| folder.host().clone());
                Self::choose_attachments(host, own, *wanted, window, cx);
            }
            BoxEvent::AttachPictures(paths) => {
                Self::attach_pictures(own, paths.clone(), FAILED_TO_PASTE, window, cx);
            }
            BoxEvent::Send { text, items, .. } => {
                let items = items.clone();
                let result = if self.page_of(draft).is_some() {
                    self.create_workspace(text, items, window, cx)
                } else {
                    let started = self.start_agent(draft, text, items, window, cx);
                    started.map_err(Into::into)
                };
                if let Err(why) = result {
                    own.update(cx, |own, cx| own.sent(Err(why), window, cx));
                }
            }
            BoxEvent::Pick { provider, model } => {
                self.change_new_agent(draft, window, cx, |form, known, last| {
                    form.pick(known, last, provider, model);
                });
            }
            BoxEvent::Choose(choice) => {
                self.change_new_agent(draft, window, cx, |form, known, last| {
                    form.choose(known, last, choice.clone());
                });
            }
            BoxEvent::RetryProvider(provider) => {
                let folder = self.folder_of_new(draft);
                let of = folder.as_ref().and_then(|folder| self.hosts.daemon_of(folder));
                let Some((daemon, folder)) = of else {
                    return;
                };
                let answer = daemon.retry_provider(folder, provider);
                cx.spawn(async move |_, cx| {
                    // If it still fails, the list says why.
                    let _ = answer.await;
                    own.update(cx, |own, cx| own.retried(cx));
                })
                .detach();
            }
            BoxEvent::Profile(act) => self.hear_profile_of_new(draft, act, window, cx),
            BoxEvent::SearchFiles(query) => {
                if let Some(folder) = self.folder_of_new(draft) {
                    self.search_files(&own, &folder, query, cx);
                }
            }
            BoxEvent::SearchReferences(text) => {
                if let Some(folder) = self.folder_of_new(draft) {
                    self.search_references(&own, &folder, text, cx);
                }
            }
            BoxEvent::ListedReferences => self.follow_repositories(cx),
            BoxEvent::LinkedChange => self.expect_change(),
            BoxEvent::FoundChange(change) => {
                self.found_change((**change).clone(), window, cx);
            }
            BoxEvent::ListCommands => {
                if let Some(setup) = self.commanded_by(draft) {
                    self.follow_commands_of_new(draft, &setup, true, window, cx);
                    self.refresh_new_agent(draft, window, cx);
                }
            }
            BoxEvent::RetryCommands => {
                if let Some(setup) = self.commanded_by(draft) {
                    self.retry_commands_of_new(draft, setup, window, cx);
                }
            }
            BoxEvent::Resized => {
                self.make_room(window, cx);
                cx.notify();
            }
            // There is nothing to see yet.
            BoxEvent::Focused
            // Its box has no commands of Paseo.
            | BoxEvent::Run(_)
            // Nothing works or waits yet.
            | BoxEvent::Stop
            | BoxEvent::ChooseAgain(_) | BoxEvent::CancelSwitch
            | BoxEvent::Edit(_)
            | BoxEvent::SendNow(_)
            | BoxEvent::Cancel(_)
            | BoxEvent::RetryQueue => {}
        }
    }

    fn commanded_by(&self, draft: &str) -> Option<Setup> {
        let folder = self.folder_of_new(draft)?;
        let host = self.host();
        let known = known(&self.hosts, &self.providers, host.as_ref(), Some(&folder));
        commanded(
            &self.new_agents.all.get(draft)?.form,
            known,
            folder.id().as_str(),
        )
    }

    fn hear_profile_of_new(
        &mut self,
        draft: &str,
        act: &ProfileAct,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match act {
            ProfileAct::Apply(id) => {
                let folder = self.folder_of_new(draft);
                let own = folder.and_then(|folder| self.hosts.at(folder.host()));
                let profile = own.and_then(|own| own.profiles.get(id));
                if let Some(profile) = profile.cloned() {
                    self.change_new_agent(draft, window, cx, |form, known, last| {
                        form.apply(known, last, &profile);
                    });
                }
            }
            // They have nothing to do with the agent.
            ProfileAct::Create(_) | ProfileAct::Edit(_) | ProfileAct::EditAll => {
                if let Some(folder) = self.folder_of_new(draft) {
                    self.manage_profile(folder.host(), act, window, cx);
                }
            }
        }
    }

    /// The next new agent starts with the same choice.
    fn change_new_agent(
        &mut self,
        draft: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
        change: impl FnOnce(&mut Form, Known<'_>, &mut LastUsed),
    ) {
        let folder = self.folder_of_new(draft);
        let host = self.host();
        let known = known(&self.hosts, &self.providers, host.as_ref(), folder.as_ref());
        let NewAgents { all, last } = &mut self.new_agents;
        if let Some(new) = all.get_mut(draft) {
            change(&mut new.form, known, last);
            storage(cx).write(LastUsed::NAME, &last.write());
        }
        self.refresh_new_agent(draft, window, cx);
    }

    /// Fails with what the user has to do first.
    fn start_agent(
        &mut self,
        draft: &str,
        text: &str,
        items: Vec<Item>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Result<(), &'static str> {
        let folder = self.folder_of_new(draft);
        let host = self.host();
        let known = known(&self.hosts, &self.providers, host.as_ref(), folder.as_ref());
        let NewAgents { all, last } = &mut self.new_agents;
        let Some(new) = all.get(draft) else {
            return Ok(());
        };
        let path = folder.as_ref().map(|folder| folder.id().as_str());
        let problem = new.form.problem(known, text, !items.is_empty(), path);
        if let Some(why) = problem {
            return Err(why);
        }
        new.form.remember(known, last);
        storage(cx).write(LastUsed::NAME, &last.write());
        let parts = parts_of(&items);
        let (pictures, attachments) = split(items);
        let prompt = Draft {
            text: text.into(),
            pictures,
            attachments,
            switch: None,
        };
        let folder = path_of(folder.as_ref());
        let Some(workspace) = &new.workspace else {
            return Ok(());
        };
        let daemon = self.hosts.daemon(&workspace.host).cloned();
        let Some(daemon) = daemon else {
            return Ok(());
        };
        let wanted = new.form.agent(known, draft, &workspace.id, folder, prompt);
        if let Some(tabs) = self.tabs.get_mut(workspace) {
            tabs.start(draft, text);
        }
        self.show_first_chat(draft, &wanted, window, cx);
        let answer = daemon.start_agent(wanted);
        let draft = draft.to_owned();
        cx.spawn_in(window, async move |screens, cx| {
            let result = answer.await;
            // The app may be closing.
            let _ = screens.update_in(cx, |screens, window, cx| {
                match result {
                    Ok(agent) => {
                        screens.parts_went(&parts, cx);
                        screens.started(&draft, agent, window, cx);
                    }
                    Err(why) => screens.did_not_start(&draft, why.to_string(), window, cx),
                }
                screens.show(window, cx);
            });
        })
        .detach();
        window.blur(cx);
        self.show(window, cx);
        Ok(())
    }

    fn show_first_chat(
        &mut self,
        draft: &str,
        agent: &NewAgent,
        window: &Window,
        cx: &mut Context<Self>,
    ) {
        let new = self.new_agents.all.get(draft);
        let Some(workspace) = new.and_then(|new| new.workspace.as_ref()) else {
            return;
        };
        // As long as it has none of its own, the agent goes by the client's name for it.
        let own = workspace.agent(draft);
        let (chat, events) = self.make_chat(&own, first_chat(agent), window, cx);
        if let Some(new) = self.new_agents.all.get_mut(draft) {
            new.starting = Some(Starting {
                chat,
                _events: events,
            });
        }
    }

    /// The new workspace is there, so its first agent starts in a tab as all others.
    pub(crate) fn move_new_agent(
        &mut self,
        draft: &str,
        workspace: WorkspaceKey,
        agent: &NewAgent,
        window: &Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(new) = self.new_agents.all.get_mut(draft) {
            new.workspace = Some(workspace);
        }
        self.show_first_chat(draft, agent, window, cx);
    }

    /// The agent goes on in the same tab and in the same chat.
    pub(crate) fn started(
        &mut self,
        draft: &str,
        agent: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // The user may have closed it. Then the agent gets a tab as any other.
        let Some(new) = self.new_agents.all.remove(draft) else {
            return;
        };
        let Some(workspace) = &new.workspace else {
            return;
        };
        self.forget_draft(workspace, draft, cx);
        if let Some(tabs) = self.tabs.get_mut(workspace) {
            tabs.started(draft, &agent);
        }
        let agent = workspace.agent(agent);
        if let Some(Starting { chat, .. }) = new.starting {
            self.hear_from(&chat, &agent, window, cx).detach();
            self.chats.insert(agent, chat);
        }
    }

    /// What the user wrote comes back.
    pub(crate) fn did_not_start(
        &mut self,
        draft: &str,
        why: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(new) = self.new_agents.all.get_mut(draft) else {
            return;
        };
        new.starting = None;
        let workspace = new.workspace.as_ref();
        if let Some(tabs) = workspace.and_then(|key| self.tabs.get_mut(key)) {
            tabs.did_not_start(draft);
        }
        let own = new.own.clone();
        own.update(cx, |own, cx| own.sent(Err(why), window, cx));
        self.greet_again(&Writes::First(draft.into()));
    }

    /// Whether the user wrote something that was not sent.
    pub(crate) fn has_written(&self, draft: &str, cx: &Context<Self>) -> bool {
        if let Some(own) = self.new_agents.box_of(draft) {
            let own = own.read(cx);
            // As in Paseo, what was said in another chat does not count.
            let is_own = |item: &Item| !matches!(item, Item::Chat(_));
            return !own.text(cx).is_empty() || own.items().iter().any(is_own);
        }
        let host = self.selected.as_ref().map(|key| &*key.host.0);
        host.is_some_and(|host| self.has_kept(host, For::New(draft), cx))
    }

    pub(crate) fn draw_new_agent(
        &self,
        draft: &str,
        window: &Window,
        cx: &Context<Self>,
    ) -> AnyElement {
        let Some(new) = self.new_agents.all.get(draft) else {
            return div().into_any_element();
        };
        let chat = new.starting.as_ref().map(|starting| starting.chat.clone());
        let can_import = chat.is_none() && !new.own.read(cx).is_large();
        let import = can_import.then(|| Self::draw_import_above(window, cx));
        let whole = div()
            .relative()
            .size_full()
            .flex()
            .flex_col()
            .child(div().flex_1().min_h_0().children(chat))
            .children(import)
            .child(dock(new.own.clone(), Sides::PLAIN, window, cx));
        let host = self
            .folder_of_new(draft)
            .map(|folder| folder.host().clone());
        self.with_drops(draft, host, Some(new.own.clone()), whole, cx)
            .into_any_element()
    }
}

/// The chat as it is to see until the agent is there.
fn first_chat(new: &NewAgent) -> Arc<OpenChat> {
    let mut chat = OpenChat::default();
    let id = new.message_id();
    chat.is_synced = true;
    if !new.prompt.is_empty() {
        let now = Time::from(Timestamp::now().as_duration().unsigned_abs());
        let row = Row::sent(&id, &new.prompt, now);
        chat.chat.rows.settled = vec![Arc::new(row)];
    }
    chat.sending = vec![id];
    Arc::new(chat)
}
