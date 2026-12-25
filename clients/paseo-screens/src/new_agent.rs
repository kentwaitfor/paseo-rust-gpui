//! The tabs for agents that are not there yet. The first message that the user sends in one starts
//! the agent, which then takes over the tab.

use std::collections::{BTreeMap, BTreeSet};
use std::mem;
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
use paseo_composer_view::{BoxEvent, Feed, MessageBox, ProfileAct};
use paseo_ui::storage::{Storage, storage};
use paseo_workspaces::{DraftSetup, Subject, WorkspaceKey};

use crate::attach::FAILED_TO_PASTE;
use crate::boxes::dock;
use crate::daemon::Told;
use crate::screens::Screens;

pub(crate) struct NewAgents {
    /// By the client's names for them.
    all: BTreeMap<String, Planned>,
    last: LastUsed,
}

/// An agent that the user is about to start.
struct Planned {
    workspace: WorkspaceKey,
    form: Form,
    own: Entity<MessageBox>,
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

fn known<'a>(
    told: &Told,
    providers: &'a BTreeMap<String, Catalog>,
    folder: Option<&str>,
) -> Known<'a> {
    let providers = folder.and_then(|folder| providers.get(folder));
    Known {
        is_connected: told.is_connected,
        providers: providers.map(|all| &**all),
    }
}

/// The agent whose commands the user can write in the box.
fn commanded(form: &Form, known: Known<'_>, folder: &str) -> Option<Setup> {
    let has_folder = !folder.trim().is_empty();
    form.commanded(known, folder).filter(|_| has_folder)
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

    pub(crate) fn shown_draft(&self) -> Option<&str> {
        match self.shown_tab()? {
            Subject::Draft(id) => Some(id),
            Subject::Agent(_) | Subject::Terminal(_) | Subject::Subagent(_) => None,
        }
    }

    fn setup_of(&self, draft: &str) -> Option<&DraftSetup> {
        self.tabs.values().find_map(|tabs| tabs.setup(draft))
    }

    /// Where the agent will work. One that goes on from another agent works in the same folder.
    pub(crate) fn folder_of_new(&self, draft: &str) -> Option<String> {
        if let Some(setup) = self.setup_of(draft) {
            return Some(setup.folder.clone());
        }
        self.place().map(|place| place.folder)
    }

    /// Brings the box of the shown one up to date.
    pub(crate) fn show_new_agent(
        &mut self,
        draft: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(workspace) = self.selected.clone() else {
            return;
        };
        let (folder, start) = (self.folder_of_new(draft), self.setup_of(draft).map(start));
        let known = known(&self.told, &self.providers, folder.as_deref());
        let mut there = self.new_agents.all.get_mut(draft);
        let mut form = match (&mut there, start) {
            // It comes back below.
            (Some(new), _) => mem::take(&mut new.form),
            (None, Some(start)) => Form::new(start),
            (None, None) => Form::default(),
        };
        form.follow(known, &self.new_agents.last);
        let folder = folder.unwrap_or_default();
        let question = form.question(known, &folder);
        let commanded = commanded(&form, known, &folder);
        let controls = self.with_profiles(form.controls(known));
        let is_in_command = |own: &Entity<MessageBox>| own.read(cx).is_in_command(cx);
        if let Some(setup) = &commanded
            && self.new_agents.box_of(draft).is_some_and(is_in_command)
        {
            self.follow_commands_of_new(draft, setup, false, window, cx);
        }
        let feed = Feed {
            controls: Some(controls),
            is_connected: self.told.is_connected,
            offers: self.offers_of_new(&folder, commanded.as_ref()),
            repository: self.repository(&folder),
            is_locked: self
                .new_agents
                .all
                .get(draft)
                .is_some_and(|new| new.starting.is_some()),
            ..Feed::default()
        };
        let own = if let Some(new) = self.new_agents.all.get_mut(draft) {
            new.form = form;
            new.own.update(cx, |own, cx| own.show(feed, cx));
            new.own.clone()
        } else {
            let host = &workspace.host.0;
            let own = self.make_box(host, For::New(draft), feed, window, cx);
            let id = draft.to_owned();
            cx.subscribe_in(&own, window, move |screens, _, event, window, cx| {
                screens.hear_new_agent(&id, event, window, cx);
            })
            .detach();
            let new = Planned {
                workspace,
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
        self.follow_repository(cx);
        self.greet(Subject::Draft(draft.into()), &own, window, cx);
    }

    fn ask_for_options(&self, draft: &str, setup: Setup, window: &Window, cx: &Context<Self>) {
        let answer = self.daemon.options(setup.clone());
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
        if self.shown_draft() == Some(draft) {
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
                let host = new.workspace.host.0.clone();
                self.keep_draft(&host, For::New(draft), &own, cx);
                self.show_tabs(cx);
                self.follow_repository(cx);
            }
            BoxEvent::Attach(wanted) => Self::choose_attachments(own, *wanted, window, cx),
            BoxEvent::AttachPictures(paths) => {
                Self::attach_pictures(own, paths.clone(), FAILED_TO_PASTE, window, cx);
            }
            BoxEvent::Send { text, items, .. } => {
                if let Err(why) = self.start_agent(draft, text, items.clone(), window, cx) {
                    own.update(cx, |own, cx| own.sent(Err(why.into()), window, cx));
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
                let Some(folder) = self.folder_of_new(draft) else {
                    return;
                };
                let answer = self.daemon.retry_provider(&folder, provider);
                cx.spawn(async move |_, cx| {
                    // If it still fails, the list says why.
                    let _ = answer.await;
                    own.update(cx, |own, cx| own.retried(cx));
                })
                .detach();
            }
            BoxEvent::Profile(act) => self.hear_profile_of_new(draft, act, window, cx),
            BoxEvent::SearchFiles(query) => {
                let folder = self.folder_of_new(draft).unwrap_or_default();
                self.search_files(&own, &folder, query, cx);
            }
            BoxEvent::SearchReferences(text) => {
                let folder = self.folder_of_new(draft).unwrap_or_default();
                self.search_references(&own, &folder, text, cx);
            }
            BoxEvent::ListedReferences => self.follow_repository(cx),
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
            // Its box has no commands of Paseo.
            BoxEvent::Run(_)
            // Nothing works or waits yet.
            | BoxEvent::Stop
            | BoxEvent::CancelSwitch
            | BoxEvent::Edit(_)
            | BoxEvent::SendNow(_)
            | BoxEvent::Cancel(_)
            | BoxEvent::RetryQueue => {}
        }
    }

    fn commanded_by(&self, draft: &str) -> Option<Setup> {
        let folder = self.folder_of_new(draft)?;
        let known = known(&self.told, &self.providers, Some(&folder));
        commanded(&self.new_agents.all.get(draft)?.form, known, &folder)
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
                if let Some(profile) = self.profiles.get(id).cloned() {
                    self.change_new_agent(draft, window, cx, |form, known, last| {
                        form.apply(known, last, &profile);
                    });
                }
            }
            ProfileAct::Create(seed) => self.create_profile(seed, window, cx),
            // Nothing asks for these until there are settings for profiles.
            ProfileAct::Edit(_) | ProfileAct::EditAll => {}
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
        let known = known(&self.told, &self.providers, folder.as_deref());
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
        let known = known(&self.told, &self.providers, folder.as_deref());
        let NewAgents { all, last } = &mut self.new_agents;
        let Some(new) = all.get(draft) else {
            return Ok(());
        };
        let problem = new
            .form
            .problem(known, text, !items.is_empty(), folder.as_deref());
        if let Some(why) = problem {
            return Err(why);
        }
        new.form.remember(known, last);
        storage(cx).write(LastUsed::NAME, &last.write());
        let (pictures, attachments) = split(items);
        let prompt = Draft {
            text: text.into(),
            pictures,
            attachments,
            switch: None,
        };
        let (workspace, folder) = (&new.workspace, folder.unwrap_or_default());
        let wanted = new.form.agent(known, draft, &workspace.id, &folder, prompt);
        if let Some(tabs) = self.tabs.get_mut(workspace) {
            tabs.start(draft, text);
        }
        let chat = self.make_chat(draft, first_chat(&wanted), window, cx);
        if let Some(new) = self.new_agents.all.get_mut(draft) {
            let (chat, events) = chat;
            new.starting = Some(Starting {
                chat,
                _events: events,
            });
        }
        let answer = self.daemon.start_agent(wanted);
        let draft = draft.to_owned();
        cx.spawn_in(window, async move |screens, cx| {
            let result = answer.await;
            // The app may be closing.
            let _ = screens.update_in(cx, |screens, window, cx| {
                match result {
                    Ok(agent) => screens.started(&draft, agent, window, cx),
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

    /// The agent goes on in the same tab and in the same chat.
    fn started(&mut self, draft: &str, agent: String, window: &mut Window, cx: &mut Context<Self>) {
        // The user may have closed it. Then the agent gets a tab as any other.
        let Some(new) = self.new_agents.all.remove(draft) else {
            return;
        };
        self.forget_draft(&new.workspace, draft, cx);
        if let Some(tabs) = self.tabs.get_mut(&new.workspace) {
            tabs.started(draft, &agent);
        }
        if let Some(Starting { chat, .. }) = new.starting {
            self.hear_from(&chat, &agent, window, cx).detach();
            self.chats.insert(agent, chat);
        }
    }

    /// What the user wrote comes back.
    fn did_not_start(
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
        if let Some(tabs) = self.tabs.get_mut(&new.workspace) {
            tabs.did_not_start(draft);
        }
        let own = new.own.clone();
        own.update(cx, |own, cx| own.sent(Err(why), window, cx));
        self.greet_again(&Subject::Draft(draft.into()));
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
        host.is_some_and(|host| self.has_kept(host, For::New(draft)))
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
        let whole = div()
            .size_full()
            .flex()
            .flex_col()
            .child(div().flex_1().min_h_0().children(chat))
            .child(dock(new.own.clone(), Sides::PLAIN, window));
        self.with_drops(draft, Some(new.own.clone()), whole, cx)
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
