//! The boxes where the user writes to the agents, and what happens with their messages.

use std::collections::{BTreeMap, BTreeSet};
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

use gpui::prelude::*;
use gpui::{
    App, Context, Div, Entity, KeystrokeEvent, Pixels, Task, WeakEntity, Window, canvas, div, px,
};
use jiff::Timestamp;
use paseo_attachments::{Item, split};
use paseo_chat_view::{Provider, Sides, reported};
use paseo_client::Failure;
use paseo_client::chats::{Activity, OpenChat};
use paseo_client::directory::{Agents, Choice, Notice, Tone};
use paseo_client::prompts::{Draft, When};
use paseo_client::providers::Catalog;
use paseo_client::synced::{AgentQueue, Shown};
use paseo_composer::controls::Controls;
use paseo_composer::{
    Context as Held, Drafts, For, Names, SendBehavior, Situation, Switching, describe, in_chat,
    present, provider_label, sent,
};
use paseo_composer_view::{BoxEvent, Enlarge, FOCUS_KEY, Feed, MessageBox, Purpose};
use paseo_protocol::{ActiveTurnBehavior, ProviderSnapshotEntry, QueuedProviderSwitch};
use paseo_ui::layout::Viewport;
use paseo_ui::pointer::Pointer;
use paseo_ui::shortcut::Keyboard;
use paseo_ui::storage::{Storage, storage};
use paseo_ui::theme::ActiveTheme;
use paseo_ui::toast::{self, Toast};
use paseo_workspaces::{Subject, WorkspaceKey};

use crate::archived::Standing;
use crate::attach::FAILED_TO_PASTE;
use crate::daemon::{Answer, Delivery, Switched, Waited, Withdrawn};
use crate::offers::{Known, Whose};
use crate::references::Followed;
use crate::screens::Screens;

pub(crate) const SPACE: Pixels = px(16.);
/// A warning of a provider is to be read before it goes.
const WARNING: Duration = Duration::from_secs(5);
/// So long after the last key, what is written is kept.
const REST: Duration = Duration::from_millis(200);

pub(crate) struct Boxes {
    /// By the agents. What is written stays while the user is elsewhere.
    all: BTreeMap<String, Entity<MessageBox>>,
    drafts: Drafts,
    /// The pictures of the drafts whose bytes are kept, by ID.
    pictures: BTreeSet<String>,
    /// The commands that they offer.
    pub(crate) commands: BTreeMap<Whose, Known>,
    /// The repository of the agent whose chat is to see.
    pub(crate) repository: Option<Followed>,
    _save: Option<Task<()>>,
    /// The other providers that agents go on with. They stay for as long as the app runs.
    switching: BTreeMap<String, Switching>,
    /// The messages that wait for the agent whose chat is to see.
    queue: Option<(String, Shown<AgentQueue>)>,
    /// The tab whose box got the caret when the user came to it.
    greeted: Option<Subject>,
    /// Beside the box below a chat, where it was last drawn.
    sides: Sides,
    /// The header has gone for the box that is to see.
    hides_header: bool,
    /// The sidebar lies over it.
    covered: Option<WeakEntity<MessageBox>>,
}

fn since_1970() -> Duration {
    Timestamp::now().as_duration().unsigned_abs()
}

impl Boxes {
    pub(crate) fn new(storage: &dyn Storage) -> Self {
        let drafts = storage.read(Drafts::NAME);
        let drafts = Drafts::read(drafts.as_deref(), |id| storage.read_bytes(id));
        // Some may be left from the last time.
        storage.keep_bytes(&drafts.pictures().map(|(id, _)| id).collect());
        Self {
            all: BTreeMap::new(),
            pictures: drafts.pictures().map(|(id, _)| id.into()).collect(),
            drafts,
            commands: BTreeMap::new(),
            repository: None,
            _save: None,
            switching: BTreeMap::new(),
            queue: None,
            greeted: None,
            sides: Sides::PLAIN,
            hides_header: false,
            covered: None,
        }
    }

    /// Together with what other windows of the app have kept since then.
    fn joined(&self, storage: &dyn Storage) -> Drafts {
        let there = storage.read(Drafts::NAME);
        let there = Drafts::read(there.as_deref(), |id| match self.drafts.picture(id) {
            Some(bytes) => Some(bytes.to_vec()),
            None => storage.read_bytes(id),
        });
        self.drafts.join(there, since_1970())
    }

    /// A picture is there before a message names it, and goes after the last one.
    fn save(&mut self, storage: &dyn Storage) {
        self.drafts = self.joined(storage);
        let now: BTreeMap<_, _> = self.drafts.pictures().collect();
        for (id, bytes) in &now {
            if !self.pictures.contains(*id) {
                storage.write_bytes(id, bytes);
            }
        }
        storage.write(Drafts::NAME, &self.drafts.write());
        let now: BTreeSet<_> = now.into_keys().collect();
        if self.pictures.iter().any(|id| !now.contains(&**id)) {
            storage.keep_bytes(&now);
        }
        self.pictures = now.into_iter().map(Into::into).collect();
    }

    pub(crate) fn sides(&self) -> Sides {
        self.sides
    }

    pub(crate) fn of(&self, agent: &str) -> Option<&Entity<MessageBox>> {
        self.all.get(agent)
    }

    pub(crate) fn keep(&mut self, agents: &BTreeSet<String>) {
        self.all.retain(|agent, _| agents.contains(agent));
        self.commands.retain(|own, _| match own {
            Whose::Agent(agent) => agents.contains(agent),
            Whose::New(_) => true,
        });
    }

    pub(crate) fn switching(&mut self, agent: &str) -> &mut Switching {
        self.switching.entry(agent.to_owned()).or_default()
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
        agent: &str,
        queue: Shown<AgentQueue>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.boxes.queue = Some((agent.to_owned(), queue));
        self.refresh_box(agent, window, cx);
    }

    /// Shows what is new in the box, if it is to see.
    pub(crate) fn refresh_box(&mut self, agent: &str, window: &mut Window, cx: &mut Context<Self>) {
        let shown = self.shown_agent().filter(|shown| shown == agent);
        let loaded = shown.and_then(|agent| self.loaded.get(&agent)?.open.clone());
        if let Some(chat) = loaded {
            self.show_box(agent, &chat, window, cx);
        }
    }

    /// Takes over which providers there are for agents in a folder.
    pub fn follow_providers(
        &mut self,
        folder: &str,
        providers: Catalog,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let labels = Arc::new(Provider::all(&providers));
        self.labels.insert(folder.to_owned(), labels);
        self.providers.insert(folder.to_owned(), providers);
        self.show_chats(window, cx);
        if let Some(agent) = self.shown_agent() {
            self.refresh_box(&agent, window, cx);
        }
        self.show_track(window, cx);
    }

    /// The providers for this agent. `None` until they came.
    pub(crate) fn providers_of(&self, agent: &str) -> Option<&[ProviderSnapshotEntry]> {
        let folder = &self.agent(agent)?.said.cwd;
        self.providers.get(folder).map(|all| &**all)
    }

    /// What is staged for an agent, if the daemon can do that.
    fn switching(&self, agent: &str) -> Option<&Switching> {
        let own = self.boxes.switching.get(agent);
        own.filter(|_| self.told.switches_providers)
    }

    fn has_staged(&self, agent: &str) -> bool {
        let said = self.agent(agent).map(|agent| &agent.said);
        let staged = said.and_then(|said| self.switching(agent)?.staged(said));
        staged.is_some()
    }

    /// Asks for the options of a provider that is staged, if they are not known.
    fn follow_switching(&mut self, id: &str, window: &Window, cx: &Context<Self>) {
        let agent = self.told.directory.agents.get(id);
        let own = self.boxes.switching.get_mut(id);
        let (Some(agent), Some(own)) = (agent, own) else {
            return;
        };
        own.follow(&agent.said);
        if !self.told.is_connected {
            own.disconnected();
        }
        if !self.told.is_connected || !self.told.switches_providers {
            return;
        }
        let providers = self.providers.get(&agent.said.cwd).map(|all| &**all);
        let Some(setup) = own.question(&agent.said, providers) else {
            return;
        };
        let answer = self.daemon.options(setup.clone());
        let id = id.to_owned();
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
    fn controls(&self, id: &str) -> Option<Controls> {
        let agent = &self.agent(id)?.said;
        let providers = self.providers_of(id);
        if let Some(staged) = self.switching(id).and_then(|own| own.staged(agent)) {
            return Some(self.with_profiles(Controls::staged(staged, providers)));
        }
        let agent = self.told.directory.wanted.of(agent);
        let can_switch = self.told.switches_providers;
        Some(self.with_profiles(Controls::of(&agent, providers, can_switch)))
    }

    fn box_feed(&self, id: &str, chat: &OpenChat) -> Feed {
        let agent = self.agent(id);
        let rows = &chat.chat.rows;
        let queue = self.boxes.queue.as_ref().filter(|(own, _)| own == id);
        let titles = Titles {
            agents: &self.told.directory.agents,
            providers: self.providers_of(id),
        };
        let queue = queue.map(|(_, queue)| present(queue, &in_chat(rows), &titles));
        let is_working = Activity::of(agent, Some(chat)).is_working;
        let switch = agent.and_then(|agent| {
            let own = self.switching(id)?;
            own.notice(&agent.said, titles.providers, is_working)
        });
        let usage = agent.and_then(|agent| agent.said.last_usage.as_ref());
        Feed {
            purpose: Purpose::Send,
            controls: self.controls(id),
            is_connected: self.told.is_connected,
            is_locked: false,
            is_blocked: self.rewinding.contains(id),
            is_stopping: agent.is_some_and(|agent| agent.stopping.is_some()),
            situation: Situation {
                behavior: self.sending.behavior,
                key: self.sending.key,
                is_working,
                waits_for_permission: agent
                    .is_some_and(|agent| !agent.said.pending_permissions.is_empty()),
                has_queue: self.told.has_queue,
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
            repository: self.repository(agent.map_or("", |agent| &agent.said.cwd)),
        }
    }

    /// Brings the box of the shown agent up to date. Where there is a keyboard, it gets the caret
    /// when the user comes to it.
    pub(crate) fn show_box(
        &mut self,
        agent: &str,
        chat: &OpenChat,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.follow_switching(agent, window, cx);
        let tab = Subject::Agent(agent.into());
        let has_come = self.boxes.greeted.as_ref() != Some(&tab);
        self.follow_commands(agent, has_come, window, cx);
        self.follow_repository(cx);
        let feed = self.box_feed(agent, chat);
        let own = if let Some(own) = self.boxes.all.get(agent) {
            own.update(cx, |own, cx| own.show(feed, cx));
            own.clone()
        } else {
            let host = self.told.host.clone().unwrap_or_default();
            let own = self.make_box(&host, For::Agent(agent), feed, window, cx);
            let id = agent.to_owned();
            cx.subscribe_in(&own, window, move |screens, _, event, window, cx| {
                screens.hear_box(&id, event, window, cx);
            })
            .detach();
            self.boxes.all.insert(agent.to_owned(), own.clone());
            // What was written before may have some already.
            self.follow_repository(cx);
            own
        };
        if self.has_box(agent) {
            self.greet(tab, &own, window, cx);
        } else {
            self.greet_again(&tab);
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
        let drafts = self.boxes.joined(&*storage(cx));
        let draft = drafts.of(host, whom);
        let album = self.album.clone();
        let own = cx.new(|cx| MessageBox::new(whom.id(), feed, draft, album, window, cx));
        cx.subscribe_in(&own, window, |screens, _, Enlarge(picture), window, cx| {
            screens.enlarge(picture.clone(), window, cx);
        })
        .detach();
        own
    }

    /// Gives the box the caret when the user comes to its tab, where there is a keyboard.
    pub(crate) fn greet(
        &mut self,
        tab: Subject,
        own: &Entity<MessageBox>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.boxes.greeted.as_ref() == Some(&tab) {
            return;
        }
        self.boxes.greeted = Some(tab);
        if !is_compact(window) && !Pointer::of(cx).is_finger() {
            own.update(cx, |own, cx| own.focus(window, cx));
        }
    }

    pub(crate) fn greet_again(&mut self, tab: &Subject) {
        if self.boxes.greeted.as_ref() == Some(tab) {
            self.boxes.greeted = None;
        }
    }

    pub(crate) fn shown_box(&self) -> Option<Entity<MessageBox>> {
        if let Some(draft) = self.shown_draft() {
            return self.new_agents.box_of(draft).cloned();
        }
        let own = match self.shown_tab()? {
            Subject::Agent(id) => self.boxes.all.get(id).filter(|_| self.has_box(id)),
            Subject::Terminal(_) | Subject::Subagent(_) | Subject::Draft(_) => None,
        };
        own.cloned()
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

    /// The keys that work wherever the caret is, unless something there needs them.
    pub(crate) fn hear_key(
        &mut self,
        event: &KeystrokeEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if event.action.is_some() {
            return;
        }
        let (key, keys) = (&event.keystroke.key, &event.keystroke.modifiers);
        let is_command = match Keyboard::of(cx) {
            Keyboard::Mac => keys.platform,
            Keyboard::Other => keys.control,
        };
        let stops = key == "escape" && !keys.modified();
        let focuses = key == FOCUS_KEY && is_command && keys.number_of_modifiers() == 1;
        let Some(own) = self.shown_box().filter(|_| stops || focuses) else {
            return;
        };
        // The settings cover it, and Escape is for them.
        let shell = self.shell.upgrade();
        if shell.is_some_and(|shell| shell.read(cx).has_front()) {
            return;
        }
        own.update(cx, |own, cx| {
            if stops {
                own.escape(window, cx);
            } else {
                own.focus(window, cx);
            }
        });
    }

    fn hear_box(
        &mut self,
        agent: &str,
        event: &BoxEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match event {
            BoxEvent::Changed => {
                let own = self.boxes.all.get(agent).cloned();
                if let (Some(own), Some(host)) = (own, self.told.host.clone()) {
                    self.keep_draft(&host, For::Agent(agent), &own, cx);
                }
                self.follow_repository(cx);
            }
            BoxEvent::Focused => self.focus_chat(agent, window, cx),
            BoxEvent::Attach(wanted) => {
                if let Some(own) = self.boxes.all.get(agent).cloned() {
                    Self::choose_attachments(own, *wanted, window, cx);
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
                let (pictures, attachments) = split(items.clone());
                let draft = Draft {
                    text: text.clone(),
                    pictures,
                    attachments,
                    switch: None,
                };
                self.send(agent, draft, *when, window, cx);
            }
            BoxEvent::Stop => {
                let answer = self.daemon.stop(agent);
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
                    let own = self.boxes.switching.entry(agent.to_owned()).or_default();
                    own.change(choice.clone());
                    self.refresh_box(agent, window, cx);
                } else {
                    self.choose_and_keep(agent, choice.clone(), window, cx);
                }
            }
            BoxEvent::CancelSwitch => {
                self.boxes
                    .switching
                    .entry(agent.to_owned())
                    .or_default()
                    .cancel();
                if let Some(own) = self.boxes.all.get(agent) {
                    own.update(cx, |own, cx| own.forgive(cx));
                }
                self.refresh_box(agent, window, cx);
            }
            BoxEvent::RetryProvider(provider) => {
                let Some(folder) = self.agent(agent).map(|agent| &agent.said.cwd) else {
                    return;
                };
                let answer = self.daemon.retry_provider(folder, provider);
                self.answer(agent, answer, window, cx, |own, _, _, _, cx| {
                    // If it still fails, the list says why.
                    own.retried(cx);
                });
            }
            BoxEvent::Edit(message) => {
                let answer = self.daemon.withdraw(agent, message, false);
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
                let answer = self.daemon.withdraw(agent, message, true);
                self.answer(agent, answer, window, cx, |own, result, _, _, cx| {
                    taken_back(own, result, cx);
                });
            }
            BoxEvent::SendNow(message) => {
                let if_working = match self.sending.behavior {
                    SendBehavior::Interrupt => ActiveTurnBehavior::Interrupt,
                    SendBehavior::Steer | SendBehavior::Queue => ActiveTurnBehavior::Steer,
                };
                let answer = self.daemon.send_now(agent, message, if_working);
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
            BoxEvent::RetryQueue => self.daemon.retry_queue(agent),
            BoxEvent::SearchFiles(query) => {
                if let Some((own, folder)) = self.box_and_folder(agent) {
                    self.search_files(own, folder, query, cx);
                }
            }
            BoxEvent::SearchReferences(text) => {
                if let Some((own, folder)) = self.box_and_folder(agent) {
                    self.search_references(own, folder, text, cx);
                }
            }
            BoxEvent::ListedReferences => self.follow_repository(cx),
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

    fn box_and_folder(&self, agent: &str) -> Option<(&Entity<MessageBox>, &str)> {
        let folder = &self.agent(agent)?.said.cwd;
        Some((self.boxes.all.get(agent)?, folder))
    }

    fn pick_model(
        &mut self,
        agent: &str,
        provider: &str,
        model: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(said) = self
            .told
            .directory
            .agents
            .get(agent)
            .map(|agent| &agent.said)
        else {
            return;
        };
        let providers = self.providers.get(&said.cwd).map(|all| &**all);
        let wanted = self.told.directory.wanted.of(said);
        let own = self.boxes.switching.entry(agent.to_owned()).or_default();
        if let Some(choice) = own.pick(&wanted, providers, provider, model) {
            self.choose_and_keep(agent, choice, window, cx);
        }
        self.refresh_box(agent, window, cx);
    }

    pub(crate) fn choose(&self, agent: &str, choice: Choice, window: &Window, cx: &Context<Self>) {
        let answer = self.daemon.choose(agent, choice);
        self.answer(agent, answer, window, cx, |_, result, _, _, cx| {
            let toast = match result {
                Ok(Some(notice)) => toast_of(notice),
                Ok(None) => return,
                Err(why) => Toast::error(why.to_string()),
            };
            toast::show(toast, cx);
        });
    }

    /// Sends a message, together with the provider that is staged.
    fn send(
        &mut self,
        agent: &str,
        mut draft: Draft,
        when: When,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let said = self.agent(agent).map(|agent| &agent.said);
        let staged = said.and_then(|said| self.switching(agent)?.next(said));
        let leaves = staged.is_some() && when != When::Later;
        if leaves {
            self.boxes
                .switching
                .entry(agent.to_owned())
                .or_default()
                .leaves();
            self.refresh_box(agent, window, cx);
        }
        draft.switch = staged.as_ref().map(|staged| staged.switch.clone());
        let answer = self.daemon.send(agent, draft, when);
        let agent = agent.to_owned();
        cx.spawn_in(window, async move |screens, cx| {
            let Delivery { result, switched } = answer.await;
            let is_sent = result.is_ok();
            // The app may be closing.
            let _ = screens.update_in(cx, |screens, window, cx| {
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
                for choice in rest {
                    screens.choose(&agent, choice, window, cx);
                }
                screens.refresh_box(&agent, window, cx);
            });
        })
        .detach();
    }

    /// Lets `take` tell the box what the daemon said.
    pub(crate) fn answer<T: 'static>(
        &self,
        agent: &str,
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
        let agent = agent.to_owned();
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

    pub(crate) fn go_to_end(&self, agent: &str, cx: &mut Context<Self>) {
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
        let (text, items) = (own.text(cx), own.items());
        let now = since_1970();
        self.boxes.drafts.edit(host, whom, text, items, now);
        self.write_drafts(cx);
    }

    /// Whether there is something that was written before and not sent.
    pub(crate) fn has_kept(&self, host: &str, whom: For<'_>) -> bool {
        let (text, items) = self.boxes.drafts.of(host, whom);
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
        self.boxes.drafts.edit(host, whom, "", &[], since_1970());
        self.write_drafts(cx);
    }

    /// The new workspace has it now.
    pub(crate) fn forget_workspace_draft(&mut self, whom: For<'_>, cx: &mut Context<Self>) {
        self.boxes.drafts.edit("", whom, "", &[], since_1970());
        self.write_drafts(cx);
    }

    /// Whether nothing else is kept for a new workspace.
    pub(crate) fn has_workspace_draft(&self, whom: For<'_>, text: &str) -> bool {
        self.boxes.drafts.of("", whom).0 == text
    }

    fn write_drafts(&mut self, cx: &mut Context<Self>) {
        self.boxes._save = Some(cx.spawn(async move |screens, cx| {
            cx.background_executor().timer(REST).await;
            let _ = screens.update(cx, |screens, cx| {
                let storage = storage(cx);
                screens.boxes.save(&*storage);
            });
        }));
    }

    /// What is below the chat: the box, or what an archived agent has in its place.
    pub(crate) fn draw_box(
        &self,
        agent: &str,
        window: &Window,
        cx: &Context<Self>,
    ) -> Option<impl IntoElement> {
        let own = self.boxes.all.get(agent);
        let has_outline = self.has_outline();
        let screens = cx.weak_entity();
        // The next frame uses the width. This one is drawn already.
        let measure = canvas(
            move |bounds, _, cx| {
                let sides =
                    Sides::beside_outline(bounds.size.width, has_outline, cx.theme().content_width);
                cx.defer(move |cx| {
                    let _ = screens.update(cx, |screens, cx| {
                        if screens.boxes.sides != sides {
                            screens.boxes.sides = sides;
                            cx.notify();
                        }
                    });
                });
            },
            |_, (), _, _| {},
        );
        let dock = match self.standing(agent) {
            Standing::Active => dock(own?.clone(), self.boxes.sides, window, cx),
            Standing::Leaving => return None,
            Standing::Archived | Standing::Returning => {
                let archived = self.draw_archived(agent, window, cx);
                below(archived, self.boxes.sides, window, cx)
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
