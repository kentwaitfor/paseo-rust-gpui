//! The boxes where the user writes to the agents, and what happens with their messages.

use std::collections::{BTreeMap, BTreeSet};
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

use gpui::prelude::*;
use gpui::{App, Context, Div, Entity, Pixels, WeakEntity, Window, canvas, div, px};
use paseo_attachments::{Item, Part, split};
use paseo_chat_view::{Provider, Sides, reported};
use paseo_client::Failure;
use paseo_client::chats::{Activity, OpenChat};
use paseo_client::directory::{Agents, Choice, Notice, Tone};
use paseo_client::prompts::{Draft, When};
use paseo_client::providers::Catalog;
use paseo_client::synced::{AgentQueue, Shown};
use paseo_composer::controls::Controls;
use paseo_composer::{
    Context as Held, For, Names, SendBehavior, Situation, Switching, describe, in_chat, present,
    provider_label, sent,
};
use paseo_composer_view::{BoxEvent, Enlarge, Feed, MessageBox, Purpose};
use paseo_protocol::{ActiveTurnBehavior, ProviderSnapshotEntry, QueuedProviderSwitch};
use paseo_ui::layout::Viewport;
use paseo_ui::pointer::Pointer;
use paseo_ui::theme::ActiveTheme;
use paseo_ui::toast::{self, Toast};
use paseo_workspaces::{AgentKey, Dock, Folder, FolderKey, HostId, Subject, WorkspaceKey};

use crate::archived::Standing;
use crate::attach::FAILED_TO_PASTE;
use crate::daemon::{Answer, Delivery, Switched, Waited, Withdrawn};
use crate::new_workspace::Page;
use crate::offers::{Known, Whose};
use crate::parts::parts_of;
use crate::references::Followed;
use crate::screens::Screens;
use crate::unsent::Unsent;

pub(crate) const SPACE: Pixels = px(16.);
/// A warning of a provider is to be read before it goes.
const WARNING: Duration = Duration::from_secs(5);

pub(crate) struct Boxes {
    /// By the agents. What is written stays while the user is elsewhere.
    all: BTreeMap<AgentKey, Entity<MessageBox>>,
    /// What is written in them.
    unsent: Entity<Unsent>,
    /// The commands that they offer.
    pub(crate) commands: BTreeMap<Whose, Known>,
    /// The repositories of the boxes that are to see, by their folders.
    pub(crate) repositories: BTreeMap<FolderKey, Followed>,
    /// The other providers that agents go on with. They stay for as long as the app runs.
    switching: BTreeMap<AgentKey, Switching>,
    /// The messages that wait for the agents whose chats are to see.
    queues: BTreeMap<AgentKey, Shown<AgentQueue>>,
    /// The agents whose boxes the user came to and has not left for others.
    here: BTreeSet<AgentKey>,
    /// Whose box got the caret when the user came to it.
    greeted: BTreeMap<Dock, Writes>,
    /// Beside each box below a chat, where it was last drawn.
    sides: BTreeMap<AgentKey, Sides>,
    /// Beside the last one of them. A new one most likely has the same.
    last_sides: Sides,
    /// The header has gone for the box that is to see.
    hides_header: bool,
    /// The sidebar lies over it.
    covered: Option<WeakEntity<MessageBox>>,
}

/// What the user writes in a box.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Writes {
    To(AgentKey),
    /// The first message of a new agent, by the client's name for it.
    First(String),
}

impl Boxes {
    pub(crate) fn new(unsent: Entity<Unsent>) -> Self {
        Self {
            all: BTreeMap::new(),
            unsent,
            commands: BTreeMap::new(),
            repositories: BTreeMap::new(),
            switching: BTreeMap::new(),
            queues: BTreeMap::new(),
            here: BTreeSet::new(),
            greeted: BTreeMap::new(),
            sides: BTreeMap::new(),
            last_sides: Sides::PLAIN,
            hides_header: false,
            covered: None,
        }
    }

    /// The space beside the box of an agent.
    pub(crate) fn sides(&self, agent: &AgentKey) -> Sides {
        self.sides.get(agent).copied().unwrap_or(self.last_sides)
    }

    /// Whether that is new.
    fn measured(&mut self, agent: &AgentKey, sides: Sides) -> bool {
        self.last_sides = sides;
        self.sides.insert(agent.clone(), sides) != Some(sides)
    }

    pub(crate) fn of(&self, agent: &AgentKey) -> Option<&Entity<MessageBox>> {
        self.all.get(agent)
    }

    pub(crate) fn keep(&mut self, agents: &BTreeSet<AgentKey>) {
        self.all.retain(|agent, _| agents.contains(agent));
        self.sides.retain(|agent, _| agents.contains(agent));
        self.commands.retain(|own, _| match own {
            Whose::Agent(agent) => agents.contains(agent),
            Whose::New(_) => true,
        });
    }

    /// Only what waits for these is to see.
    pub(crate) fn keep_queues(&mut self, agents: &BTreeSet<AgentKey>) {
        self.queues.retain(|agent, _| agents.contains(agent));
    }

    /// The user has left all others for these.
    pub(crate) fn left_for(&mut self, agents: &BTreeSet<AgentKey>) {
        self.here.retain(|agent| agents.contains(agent));
    }

    pub(crate) fn switching(&mut self, agent: &AgentKey) -> &mut Switching {
        self.switching.entry(agent.clone()).or_default()
    }
}

/// What agents are called in the messages that wait.
struct Titles<'a> {
    agents: &'a Agents,
    providers: Option<&'a [ProviderSnapshotEntry]>,
}

/// What is to do once the box heard what the daemon said.
#[derive(Default)]
pub(crate) struct After {
    /// The chat goes to its end, where a message has come.
    came: bool,
    /// The next message goes on with this provider.
    switch: Option<QueuedProviderSwitch>,
}

impl Names for Titles<'_> {
    fn agent(&self, id: &str) -> Option<&str> {
        self.agents.get(id)?.said.title.as_deref()
    }

    fn provider<'a>(&'a self, id: &'a str) -> &'a str {
        provider_label(self.providers, id)
    }
}

pub(crate) fn is_compact(window: &Window) -> bool {
    let size = window.viewport_size();
    Viewport::new(size.width.into(), size.height.into()).is_compact()
}

impl Screens {
    /// Takes over which messages wait for an agent.
    pub fn follow_queue(
        &mut self,
        agent: &AgentKey,
        queue: Shown<AgentQueue>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.boxes.queues.insert(agent.clone(), queue);
        self.refresh_box(agent, window, cx);
    }

    /// Shows what is new in the box, if it is to see.
    pub(crate) fn refresh_box(
        &mut self,
        agent: &AgentKey,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let is_seen = self.seen_agents().contains(agent);
        let chat = self.chat_of(agent).filter(|_| is_seen);
        if let Some(chat) = chat.and_then(|chat| chat.open.clone()) {
            self.show_box(agent, &chat, window, cx);
        }
    }

    /// Takes over which providers there are for agents in a folder.
    pub fn follow_providers(
        &mut self,
        folder: FolderKey,
        providers: Catalog,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let labels = Arc::new(Provider::all(&providers));
        self.labels.insert(folder.clone(), labels);
        self.providers.insert(folder, providers);
        self.show_chats(window, cx);
        for agent in self.seen_agents() {
            self.refresh_box(&agent, window, cx);
        }
        self.show_tracks(window, cx);
    }

    /// The providers for this agent. `None` until they came.
    pub(crate) fn providers_of(&self, agent: &AgentKey) -> Option<&[ProviderSnapshotEntry]> {
        let folder = self.folder_of(agent)?;
        self.providers.get(&folder).map(|all| &**all)
    }

    /// Where an agent works.
    pub(crate) fn folder_of(&self, agent: &AgentKey) -> Option<FolderKey> {
        let said = &self.agent(agent)?.said;
        Some(agent.beside(Folder::new(&*said.cwd)))
    }

    /// What is staged for an agent, if the daemon can do that.
    fn switching(&self, agent: &AgentKey) -> Option<&Switching> {
        let own = self.boxes.switching.get(agent);
        own.filter(|_| self.hosts.told(agent.host()).switches_providers)
    }

    fn has_staged(&self, agent: &AgentKey) -> bool {
        let said = self.agent(agent).map(|agent| &agent.said);
        let staged = said.and_then(|said| self.switching(agent)?.staged(said));
        staged.is_some()
    }

    /// Asks for the options of a provider that is staged, if they are not known.
    fn follow_switching(&mut self, id: &AgentKey, window: &Window, cx: &Context<Self>) {
        let agent = self.hosts.agent(id);
        let own = self.boxes.switching.get_mut(id);
        let (Some(agent), Some(own)) = (agent, own) else {
            return;
        };
        own.follow(&agent.said);
        let told = self.hosts.told(id.host());
        if !told.is_connected {
            own.disconnected();
        }
        if !told.is_connected || !told.switches_providers {
            return;
        }
        let folder = id.beside(Folder::new(&*agent.said.cwd));
        let providers = self.providers.get(&folder).map(|all| &**all);
        let setup = own.question(&agent.said, providers);
        let Some((setup, daemon)) = setup.zip(self.hosts.daemon(id.host())) else {
            return;
        };
        let answer = daemon.options(setup.clone());
        let id = id.clone();
        cx.spawn_in(window, async move |screens, cx| {
            // As in Paseo, there are no options if the daemon does not tell them.
            let Ok(available) = answer.await else { return };
            // The app may be closing.
            let _ = screens.update_in(cx, |screens, window, cx| {
                if let Some(own) = screens.boxes.switching.get_mut(&id) {
                    own.told(setup, available);
                }
                screens.refresh_box(&id, window, cx);
            });
        })
        .detach();
    }

    /// The agent as the user wants it, also while the daemon does not know that yet.
    fn controls(&self, id: &AgentKey) -> Option<Controls> {
        let agent = &self.agent(id)?.said;
        let providers = self.providers_of(id);
        if let Some(staged) = self.switching(id).and_then(|own| own.staged(agent)) {
            let controls = Controls::staged(staged, providers);
            return Some(self.with_profiles(id.host(), controls));
        }
        let told = self.hosts.told(id.host());
        let agent = told.directory.wanted.of(agent);
        let controls = Controls::of(&agent, providers, told.switches_providers);
        Some(self.with_profiles(id.host(), controls))
    }

    fn box_feed(&self, id: &AgentKey, chat: &OpenChat) -> Feed {
        let (told, agent) = (self.hosts.told(id.host()), self.agent(id));
        let rows = &chat.chat.rows;
        let queue = self.boxes.queues.get(id);
        let titles = Titles {
            agents: &told.directory.agents,
            providers: self.providers_of(id),
        };
        let queue = queue.map(|queue| present(queue, &in_chat(rows), &titles));
        let is_working = Activity::of(agent, Some(chat)).is_working;
        let switch = agent.and_then(|agent| {
            let own = self.switching(id)?;
            own.notice(&agent.said, titles.providers, is_working)
        });
        let usage = agent.and_then(|agent| agent.said.last_usage.as_ref());
        Feed {
            purpose: Purpose::Send,
            controls: self.controls(id),
            is_connected: told.is_connected,
            is_locked: false,
            is_blocked: self.rewinding.contains(id),
            is_stopping: agent.is_some_and(|agent| agent.stopping.is_some()),
            situation: Situation {
                behavior: self.sending.behavior,
                key: self.sending.key,
                is_working,
                waits_for_permission: agent
                    .is_some_and(|agent| !agent.said.pending_permissions.is_empty()),
                has_queue: told.has_queue,
                switches: self.has_staged(id),
            },
            context: Some(Held::of(usage)),
            session: agent
                .and_then(|agent| agent.said.session_metrics.as_deref())
                .map_or_else(Rc::default, reported),
            queue: queue.unwrap_or_default(),
            switch,
            sent: Rc::from(sent(rows)),
            offers: self.offers(id),
            parts: self.parts(),
            repository: self.repository(self.folder_of(id).as_ref()),
        }
    }

    /// Brings the box of an agent up to date whose chat is to see. Where there is a keyboard, it gets
    /// the caret when the user comes to it.
    pub(crate) fn show_box(
        &mut self,
        agent: &AgentKey,
        chat: &OpenChat,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.follow_switching(agent, window, cx);
        let writes = Writes::To(agent.clone());
        let has_come = !self.boxes.here.contains(agent);
        self.follow_commands(agent, has_come, window, cx);
        self.follow_repositories(cx);
        let feed = self.box_feed(agent, chat);
        let own = if let Some(own) = self.boxes.all.get(agent) {
            own.update(cx, |own, cx| own.show(feed, cx));
            own.clone()
        } else {
            let own = self.make_box(
                &agent.host().0,
                For::Agent(agent.id().as_str()),
                feed,
                window,
                cx,
            );
            let id = agent.clone();
            cx.subscribe_in(&own, window, move |screens, _, event, window, cx| {
                screens.hear_box(&id, event, window, cx);
            })
            .detach();
            self.boxes.all.insert(agent.clone(), own.clone());
            // What was written before may have some already.
            self.follow_repositories(cx);
            own
        };
        if self.has_box(agent) {
            self.boxes.here.insert(agent.clone());
            self.greet(writes, &own, window, cx);
        } else {
            self.boxes.here.remove(agent);
            self.greet_again(&writes);
        }
    }

    /// With what the user had written there before.
    pub(crate) fn make_box(
        &self,
        host: &str,
        whom: For<'_>,
        feed: Feed,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Entity<MessageBox> {
        let unsent = self.boxes.unsent.clone();
        let (text, items) = unsent.update(cx, |unsent, cx| unsent.look(host, whom, cx));
        // The box of a new workspace stays while the user goes from one daemon to another.
        let host = Some(HostId(host.into())).filter(|host| !host.0.is_empty());
        let album = self.album(host.or_else(|| self.host()).as_ref());
        let own = cx.new(|cx| {
            let draft = (&*text, items);
            MessageBox::new(whom.id(), feed, draft, album, window, cx)
        });
        cx.subscribe_in(&own, window, |screens, _, Enlarge(picture), window, cx| {
            screens.enlarge(picture.clone(), window, cx);
        })
        .detach();
        own
    }

    /// Gives the box the caret when the user comes to its tab, where there is a keyboard. Another one
    /// that is to see at the same time does not get it, except in the explorer.
    pub(crate) fn greet(
        &mut self,
        writes: Writes,
        own: &Entity<MessageBox>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let is_shown = match &writes {
            Writes::To(agent) => self.shown_agent().as_ref() == Some(agent),
            Writes::First(draft) => self.shown_draft() == Some(draft),
        };
        let is_beside = || {
            self.explorer_key().is_some_and(|tab| match &writes {
                Writes::To(agent) => tab.agent().as_ref() == Some(agent),
                Writes::First(draft) => tab.subject == Subject::Draft(draft.clone()),
            })
        };
        let dock = match is_shown {
            true => Dock::Main,
            false if is_beside() => Dock::Explorer,
            false => return,
        };
        if self.boxes.greeted.get(&dock) == Some(&writes) {
            return;
        }
        self.boxes.greeted.insert(dock, writes);
        if !is_compact(window) && !Pointer::of(cx).is_finger() {
            own.update(cx, |own, cx| own.focus(window, cx));
        }
    }

    pub(crate) fn greet_again(&mut self, writes: &Writes) {
        self.boxes.greeted.retain(|_, greeted| greeted != writes);
    }

    pub(crate) fn shown_box(&self) -> Option<Entity<MessageBox>> {
        if let Some(own) = self.page.as_ref().and_then(Page::terminal_box) {
            return Some(own.clone());
        }
        if let Some(draft) = self.shown_draft() {
            return self.new_agents.box_of(draft).cloned();
        }
        let agent = self.shown_agent().filter(|agent| self.has_box(agent))?;
        self.boxes.all.get(&agent).cloned()
    }

    /// What the box offers would lie over the sidebar of a phone.
    pub(crate) fn cover_box(&mut self, is_covered: bool, cx: &mut Context<Self>) {
        if is_covered == self.boxes.covered.is_some() {
            return;
        }
        let shown = self.shown_box().filter(|_| is_covered);
        if let Some(own) = &shown {
            own.update(cx, |own, cx| own.set_covered(true, cx));
        }
        let before = std::mem::replace(&mut self.boxes.covered, shown.map(|own| own.downgrade()));
        // It may be gone by then.
        let _ = before.map(|own| own.update(cx, |own, cx| own.set_covered(false, cx)));
    }

    fn hear_box(
        &mut self,
        agent: &AgentKey,
        event: &BoxEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some((daemon, id)) = self.hosts.daemon_of(agent) else {
            return;
        };
        match event {
            BoxEvent::Changed => {
                if let Some(own) = self.boxes.all.get(agent).cloned() {
                    self.keep_draft(&agent.host().0, For::Agent(agent.id().as_str()), &own, cx);
                }
                self.follow_repositories(cx);
            }
            BoxEvent::OpenChanges => self.open_changes(cx),
            BoxEvent::Dropped(part) => self.drop_part(part, cx),
            BoxEvent::Focused => self.focus_chat(agent, window, cx),
            BoxEvent::Attach(wanted) => {
                if let Some(own) = self.boxes.all.get(agent).cloned() {
                    let host = Some(agent.host().clone());
                    Self::choose_attachments(host, own, *wanted, window, cx);
                }
            }
            BoxEvent::AttachPictures(paths) => {
                if let Some(own) = self.boxes.all.get(agent).cloned() {
                    Self::attach_pictures(own, paths.clone(), FAILED_TO_PASTE, window, cx);
                }
            }
            BoxEvent::Send { text, items, when } => {
                if *when != When::Later {
                    self.go_to_end(agent, cx);
                }
                let parts = parts_of(items);
                let (pictures, attachments) = split(items.clone());
                let draft = Draft {
                    text: text.clone(),
                    pictures,
                    attachments,
                    switch: None,
                };
                self.send(agent, draft, parts, *when, window, cx);
            }
            BoxEvent::Stop => {
                let answer = daemon.stop(id);
                self.answer(agent, answer, window, cx, |_, result, _, _, cx| {
                    if let Err(why) = result {
                        toast::show(Toast::error(why.to_string()), cx);
                    }
                });
            }
            BoxEvent::Pick { provider, model } => {
                self.pick_model(agent, provider, model, window, cx);
            }
            BoxEvent::Choose(choice) => {
                if self.has_staged(agent) {
                    let own = self.boxes.switching.entry(agent.clone()).or_default();
                    own.change(choice.clone());
                    self.refresh_box(agent, window, cx);
                } else {
                    self.choose_and_keep(agent, choice.clone(), window, cx);
                }
            }
            BoxEvent::ChooseAgain(choice) => {
                self.choose_for_new(agent, choice.clone(), window, cx);
            }
            BoxEvent::CancelSwitch => {
                self.boxes
                    .switching
                    .entry(agent.clone())
                    .or_default()
                    .cancel();
                if let Some(own) = self.boxes.all.get(agent) {
                    own.update(cx, |own, cx| own.forgive(cx));
                }
                self.refresh_box(agent, window, cx);
            }
            BoxEvent::RetryProvider(provider) => {
                let Some(folder) = self.folder_of(agent) else {
                    return;
                };
                let answer = daemon.retry_provider(folder.id(), provider);
                self.answer(agent, answer, window, cx, |own, _, _, _, cx| {
                    // If it still fails, the list says why.
                    own.retried(cx);
                });
            }
            BoxEvent::Edit(message) => {
                let answer = daemon.withdraw(id, message, false);
                self.answer(
                    agent,
                    answer,
                    window,
                    cx,
                    |own, result, after, window, cx| {
                        let Some(back) = taken_back(own, result, cx) else {
                            return;
                        };
                        after.switch = back.switch;
                        let items = back.attachments.into_iter().map(Item::Returned);
                        own.put_back(&back.text, items.collect(), window, cx);
                        own.focus(window, cx);
                    },
                );
            }
            BoxEvent::Cancel(message) => {
                let answer = daemon.withdraw(id, message, true);
                self.answer(agent, answer, window, cx, |own, result, _, _, cx| {
                    taken_back(own, result, cx);
                });
            }
            BoxEvent::SendNow(message) => {
                let if_working = match self.sending.behavior {
                    SendBehavior::Interrupt => ActiveTurnBehavior::Interrupt,
                    SendBehavior::Steer | SendBehavior::Queue => ActiveTurnBehavior::Steer,
                };
                let answer = daemon.send_now(id, message, if_working);
                self.answer(
                    agent,
                    answer,
                    window,
                    cx,
                    |own, result, after, _, cx| match result {
                        Ok(is_sent) => after.came = is_sent,
                        Err(why) => own.fail(describe(&why), cx),
                    },
                );
            }
            BoxEvent::RetryQueue => daemon.retry_queue(id),
            BoxEvent::SearchFiles(query) => {
                if let Some((own, folder)) = self.box_and_folder(agent) {
                    self.search_files(own, &folder, query, cx);
                }
            }
            BoxEvent::SearchReferences(text) => {
                if let Some((own, folder)) = self.box_and_folder(agent) {
                    self.search_references(own, &folder, text, cx);
                }
            }
            BoxEvent::ListedReferences => self.follow_repositories(cx),
            // They came when the user came to the chat.
            BoxEvent::ListCommands => {}
            // Its workspace is there already.
            BoxEvent::LinkedChange | BoxEvent::FoundChange(_) => {}
            BoxEvent::RetryCommands => self.retry_commands(agent, window, cx),
            BoxEvent::Run(own) => self.run(agent, *own, window, cx),
            BoxEvent::Resized => {
                self.make_room(window, cx);
                cx.notify();
            }
            BoxEvent::Profile(act) => self.hear_profile(agent, act, window, cx),
        }
    }

    fn box_and_folder(&self, agent: &AgentKey) -> Option<(&Entity<MessageBox>, FolderKey)> {
        Some((self.boxes.all.get(agent)?, self.folder_of(agent)?))
    }

    fn pick_model(
        &mut self,
        agent: &AgentKey,
        provider: &str,
        model: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(said) = self.hosts.agent(agent).map(|agent| &agent.said) else {
            return;
        };
        let folder = agent.beside(Folder::new(&*said.cwd));
        let providers = self.providers.get(&folder).map(|all| &**all);
        let wanted = self.hosts.told(agent.host()).directory.wanted.of(said);
        let own = self.boxes.switching.entry(agent.clone()).or_default();
        if let Some(choice) = own.pick(&wanted, providers, provider, model) {
            self.choose_and_keep(agent, choice, window, cx);
        }
        self.refresh_box(agent, window, cx);
    }

    pub(crate) fn choose(
        &self,
        agent: &AgentKey,
        choice: Choice,
        window: &Window,
        cx: &Context<Self>,
    ) {
        let Some((daemon, id)) = self.hosts.daemon_of(agent) else {
            return;
        };
        let answer = daemon.choose(id, choice);
        self.answer(agent, answer, window, cx, |_, result, _, _, cx| {
            let toast = match result {
                Ok(Some(notice)) => toast_of(notice),
                Ok(None) => return,
                Err(why) => Toast::error(why.to_string()),
            };
            toast::show(toast, cx);
        });
    }

    /// As [`Self::choose`], for a provider that the agent has only just got. The box says it if that
    /// goes wrong, and offers to try again.
    fn choose_for_new(
        &self,
        agent: &AgentKey,
        choice: Choice,
        window: &Window,
        cx: &Context<Self>,
    ) {
        let Some((daemon, id)) = self.hosts.daemon_of(agent) else {
            return;
        };
        let answer = daemon.choose(id, choice.clone());
        self.answer(
            agent,
            answer,
            window,
            cx,
            |own, result, _, _, cx| match result {
                Ok(_) => own.accept(cx),
                Err(why) => own.refuse(choice, describe(&why), cx),
            },
        );
    }

    /// Sends a message, together with the provider that is staged.
    fn send(
        &mut self,
        agent: &AgentKey,
        mut draft: Draft,
        parts: Vec<Part>,
        when: When,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(daemon) = self.hosts.daemon(agent.host()).cloned() else {
            return;
        };
        let said = self.agent(agent).map(|agent| &agent.said);
        let staged = said.and_then(|said| self.switching(agent)?.next(said));
        let leaves = staged.is_some() && when != When::Later;
        if leaves {
            self.boxes
                .switching
                .entry(agent.clone())
                .or_default()
                .leaves();
            self.refresh_box(agent, window, cx);
        }
        draft.switch = staged.as_ref().map(|staged| staged.switch.clone());
        let answer = daemon.send(agent.id(), draft, when);
        let agent = agent.clone();
        cx.spawn_in(window, async move |screens, cx| {
            let Delivery { result, switched } = answer.await;
            let is_sent = result.is_ok();
            // The app may be closing.
            let _ = screens.update_in(cx, |screens, window, cx| {
                if is_sent {
                    screens.parts_went(&parts, cx);
                }
                if let Some(own) = screens.boxes.all.get(&agent).cloned() {
                    let result = result.map_err(|why| describe(&why));
                    own.update(cx, |own, cx| own.sent(result, window, cx));
                }
                if is_sent {
                    screens.focus_chat(&agent, window, cx);
                }
                let Some(staged) = staged else { return };
                let own = screens.boxes.switching.entry(agent.clone()).or_default();
                let rest = match switched {
                    Switched::No => Vec::new(),
                    Switched::Later => {
                        own.taken(&staged);
                        Vec::new()
                    }
                    Switched::To(provider) => own.went_on(&staged, &provider),
                };
                if leaves {
                    own.arrived();
                }
                // All at once, so that the user can try all of it again.
                if !rest.is_empty() {
                    screens.choose_for_new(&agent, Choice::Several(rest), window, cx);
                }
                screens.refresh_box(&agent, window, cx);
            });
        })
        .detach();
    }

    /// Lets `take` tell the box what the daemon said.
    pub(crate) fn answer<T: 'static>(
        &self,
        agent: &AgentKey,
        answer: Answer<T>,
        window: &Window,
        cx: &Context<Self>,
        take: impl FnOnce(
            &mut MessageBox,
            Result<T, Failure>,
            &mut After,
            &mut Window,
            &mut Context<MessageBox>,
        ) + 'static,
    ) {
        let agent = agent.clone();
        cx.spawn_in(window, async move |screens, cx| {
            let result = answer.await;
            // The app may be closing.
            let _ = screens.update_in(cx, |screens, window, cx| {
                let Some(own) = screens.boxes.all.get(&agent).cloned() else {
                    return;
                };
                let mut after = After::default();
                own.update(cx, |own, cx| take(own, result, &mut after, window, cx));
                if after.came {
                    screens.go_to_end(&agent, cx);
                }
                if let Some(switch) = after.switch {
                    let own = screens.boxes.switching.entry(agent.clone()).or_default();
                    own.take_back(&switch);
                    screens.refresh_box(&agent, window, cx);
                }
            });
        })
        .detach();
    }

    pub(crate) fn go_to_end(&self, agent: &AgentKey, cx: &mut Context<Self>) {
        if let Some(chat) = self.chats.get(agent) {
            chat.update(cx, |chat, cx| chat.go_to_end(cx));
        }
    }

    pub(crate) fn keep_draft(
        &mut self,
        host: &str,
        whom: For<'_>,
        own: &Entity<MessageBox>,
        cx: &mut Context<Self>,
    ) {
        let own = own.read(cx);
        let (text, items) = (own.text(cx).to_owned(), own.items().to_vec());
        self.edit_draft(host, whom, (&text, &items), cx);
    }

    fn edit_draft(
        &self,
        host: &str,
        whom: For<'_>,
        written: (&str, &[Item]),
        cx: &mut Context<Self>,
    ) {
        let by = cx.entity_id();
        self.boxes
            .unsent
            .update(cx, |unsent, cx| unsent.edit(by, host, whom, written, cx));
    }

    /// Changes what was added to a message whose box is not here.
    pub(crate) fn change_draft(
        &self,
        host: &str,
        whom: For<'_>,
        change: impl FnOnce(Vec<Item>) -> Vec<Item>,
        cx: &mut Context<Self>,
    ) {
        let (text, items) = self.boxes.unsent.read(cx).draft(host, whom);
        let (text, items) = (text.to_owned(), change(items));
        self.edit_draft(host, whom, (&text, &items), cx);
    }

    /// The boxes of this window, each with the key of its draft.
    pub(crate) fn drafted(&self) -> Vec<(String, Entity<MessageBox>)> {
        let agents = self.boxes.all.iter().map(|(agent, own)| {
            let whom = For::Agent(agent.id().as_str());
            (whom.key(&agent.host().0), own.clone())
        });
        agents.chain(self.new_agents.drafted()).collect()
    }

    /// Whether there is something that was written before and not sent.
    pub(crate) fn has_kept(&self, host: &str, whom: For<'_>, cx: &App) -> bool {
        let (text, items) = self.boxes.unsent.read(cx).draft(host, whom);
        !text.is_empty() || !items.is_empty()
    }

    /// Nobody needs what was written for this new agent any more.
    pub(crate) fn forget_draft(
        &mut self,
        workspace: &WorkspaceKey,
        draft: &str,
        cx: &mut Context<Self>,
    ) {
        let (host, whom) = (&workspace.host.0, For::New(draft));
        self.edit_draft(host, whom, ("", &[]), cx);
    }

    /// The new workspace has it now.
    pub(crate) fn forget_workspace_draft(&mut self, whom: For<'_>, cx: &mut Context<Self>) {
        self.edit_draft("", whom, ("", &[]), cx);
    }

    /// Whether nothing else is kept for a new workspace.
    pub(crate) fn has_workspace_draft(&self, whom: For<'_>, text: &str, cx: &App) -> bool {
        self.boxes.unsent.read(cx).draft("", whom).0 == text
    }

    /// What is below the chat: the box, or what an archived agent has in its place.
    pub(crate) fn draw_box(
        &self,
        agent: &AgentKey,
        window: &Window,
        cx: &Context<Self>,
    ) -> Option<impl IntoElement> {
        let own = self.boxes.all.get(agent);
        let has_outline = self.has_outline(agent.host());
        let sides = self.boxes.sides(agent);
        let (screens, id) = (cx.weak_entity(), agent.clone());
        // The next frame uses the width. This one is drawn already.
        let measure = canvas(
            move |bounds, _, cx| {
                let sides =
                    Sides::beside_outline(bounds.size.width, has_outline, cx.theme().content_width);
                cx.defer(move |cx| {
                    let _ = screens.update(cx, |screens, cx| {
                        if screens.boxes.measured(&id, sides) {
                            cx.notify();
                        }
                    });
                });
            },
            |_, (), _, _| {},
        );
        let dock = match self.standing(agent) {
            Standing::Active => dock(own?.clone(), sides, window, cx),
            Standing::Leaving => return None,
            Standing::Archived | Standing::Returning => {
                let archived = self.draw_archived(agent, window, cx);
                below(archived, sides, window, cx)
            }
        };
        Some(dock.child(measure.absolute().size_full()))
    }

    /// A large box also gets the place of the header, but in a workspace only where the window is as
    /// narrow as a phone.
    pub(crate) fn make_room(&mut self, window: &Window, cx: &mut Context<Self>) {
        let is_large = (self.shown_box()).is_some_and(|own| own.read(cx).is_large());
        let hides = is_large && (self.page.is_some() || is_compact(window));
        if self.boxes.hides_header != hides {
            self.boxes.hides_header = hides;
            let shell = self.shell.clone();
            // The window may be drawing right now.
            cx.defer(move |cx| {
                // Without the shell there is no header either.
                let _ = shell.update(cx, |shell, cx| shell.hide_header(hides, cx));
            });
        }
    }
}

/// The box at the bottom, with its space around it. A large one lies over all of what it is in.
pub(crate) fn dock(own: Entity<MessageBox>, sides: Sides, window: &Window, cx: &App) -> Div {
    let insets = window.insets();
    if own.read(cx).is_large() {
        let safe = insets.safe_area;
        return div()
            .absolute()
            .inset_0()
            .occlude()
            .pt(safe.top)
            .pr(safe.right)
            .pb(insets.ime.bottom.max(safe.bottom))
            .pl(safe.left)
            .bg(cx.theme().colors.surface1)
            .child(own);
    }
    below(own, sides, window, cx)
}

/// At the bottom, with space around it.
fn below(what: impl IntoElement, sides: Sides, window: &Window, cx: &App) -> Div {
    let insets = window.insets();
    let below = if insets.ime.bottom > px(0.) {
        insets.ime.bottom + SPACE
    } else {
        insets.safe_area.bottom.max(SPACE)
    };
    div()
        .relative()
        .w_full()
        .min_h_0()
        .pl(sides.left)
        .pr(sides.right)
        .pb(below)
        .flex()
        .justify_center()
        .child(
            div()
                .w_full()
                .min_h_0()
                .max_w(cx.theme().content_width)
                .flex()
                .child(what),
        )
}

pub(crate) fn toast_of(notice: Notice) -> Toast {
    match notice.tone {
        Tone::Info => Toast::info(notice.text),
        Tone::Warning => Toast::warning(notice.text).stays(WARNING),
        Tone::Error => Toast::error(notice.text),
    }
}

/// What a message said that does not wait any more. Otherwise the box says why it still does.
fn taken_back(
    own: &mut MessageBox,
    result: Result<Withdrawn, Failure>,
    cx: &mut Context<MessageBox>,
) -> Option<Box<Waited>> {
    match result {
        Ok(Withdrawn::Message(waited)) => return Some(waited),
        Ok(Withdrawn::Busy) => {}
        Ok(Withdrawn::TooLate) => {
            toast::show(Toast::error("Message is already sending"), cx);
        }
        Err(why) => own.fail(describe(&why), cx),
    }
    None
}
