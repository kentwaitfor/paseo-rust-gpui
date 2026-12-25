//! The boxes where the user writes to the agents, and what happens with their messages.

use std::collections::{BTreeMap, BTreeSet};
use std::rc::Rc;
use std::time::Duration;

use gpui::prelude::*;
use gpui::{Context, Entity, KeystrokeEvent, Pixels, Task, Window, div, px};
use jiff::Timestamp;
use paseo_client::Failure;
use paseo_client::chats::{Activity, OpenChat};
use paseo_client::directory::{Agents, Tone};
use paseo_client::prompts::When;
use paseo_client::providers::Catalog;
use paseo_client::synced::{AgentQueue, Shown};
use paseo_composer::controls::Controls;
use paseo_composer::{
    Context as Held, Drafts, Names, SendBehavior, Situation, describe, in_chat, present, sent,
};
use paseo_composer_view::{BoxEvent, FOCUS_KEY, Feed, MessageBox};
use paseo_protocol::ActiveTurnBehavior;
use paseo_ui::layout::Viewport;
use paseo_ui::pointer::Pointer;
use paseo_ui::shortcut::Keyboard;
use paseo_ui::storage::{Storage, storage};

use crate::daemon::{Answer, Withdrawn};
use crate::screens::Screens;

/// The box is as wide as the chat above it.
const WIDEST: Pixels = px(820.);
const SPACE: Pixels = px(16.);
/// So long after the last key, what is written is kept.
const REST: Duration = Duration::from_millis(200);

pub(crate) struct Boxes {
    /// By the agents. What is written stays while the user is elsewhere.
    all: BTreeMap<String, Entity<MessageBox>>,
    drafts: Drafts,
    _save: Option<Task<()>>,
    /// The messages that wait for the agent whose chat is to see.
    queue: Option<(String, Shown<AgentQueue>)>,
    /// The agent whose box got the caret when its chat came.
    greeted: Option<String>,
}

impl Boxes {
    pub(crate) fn new(storage: &dyn Storage) -> Self {
        Self {
            all: BTreeMap::new(),
            drafts: Drafts::read(storage.read(Drafts::NAME).as_deref()),
            _save: None,
            queue: None,
            greeted: None,
        }
    }

    pub(crate) fn keep(&mut self, agents: &BTreeSet<String>) {
        self.all.retain(|agent, _| agents.contains(agent));
    }
}

/// What agents are called in the messages that wait.
struct Titles<'a>(&'a Agents);

impl Names for Titles<'_> {
    fn agent(&self, id: &str) -> Option<&str> {
        self.0.get(id)?.said.title.as_deref()
    }

    fn provider<'a>(&'a self, id: &'a str) -> &'a str {
        // The daemon is not asked for its providers yet.
        id
    }
}

fn is_compact(window: &Window) -> bool {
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
        self.providers.insert(folder.to_owned(), providers);
        let shown = self.shown_agent();
        let chat = shown.as_ref().and_then(|agent| self.loaded.get(agent));
        if let (Some(agent), Some(chat)) = (&shown, chat.and_then(|chat| chat.open.clone())) {
            self.show_box(agent, &chat, window, cx);
        }
    }

    /// The agent as the user wants it, also while the daemon does not know that yet.
    fn controls(&self, agent: &str) -> Option<Controls> {
        let agent = &self.agent(agent)?.said;
        let providers = self.providers.get(&agent.cwd);
        let agent = self.told.directory.wanted.of(agent);
        Some(Controls::of(&agent, providers.map(|all| &**all)))
    }

    fn box_feed(&self, id: &str, chat: &OpenChat) -> Feed {
        let agent = self.agent(id);
        let rows = &chat.chat.rows;
        let queue = self.boxes.queue.as_ref().filter(|(own, _)| own == id);
        let queue = queue
            .map(|(_, queue)| present(queue, &in_chat(rows), &Titles(&self.told.directory.agents)));
        let usage = agent.and_then(|agent| agent.said.last_usage.as_ref());
        Feed {
            controls: self.controls(id),
            is_connected: self.told.is_connected,
            is_stopping: agent.is_some_and(|agent| agent.stopping.is_some()),
            situation: Situation {
                // There are no settings yet.
                behavior: SendBehavior::default(),
                is_working: Activity::of(agent, Some(chat)).is_working,
                waits_for_permission: agent
                    .is_some_and(|agent| !agent.said.pending_permissions.is_empty()),
                has_queue: self.told.has_queue,
            },
            context: Held::of(usage),
            queue: queue.unwrap_or_default(),
            sent: Rc::from(sent(rows)),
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
        let feed = self.box_feed(agent, chat);
        let own = if let Some(own) = self.boxes.all.get(agent) {
            own.update(cx, |own, cx| own.show(feed, cx));
            own.clone()
        } else {
            let host = self.told.host.as_deref().unwrap_or_default();
            let text = self.boxes.drafts.text(host, agent);
            let own = cx.new(|cx| MessageBox::new(feed, text, window, cx));
            let id = agent.to_owned();
            cx.subscribe_in(&own, window, move |screens, _, event, window, cx| {
                screens.hear_box(&id, event, window, cx);
            })
            .detach();
            self.boxes.all.insert(agent.to_owned(), own.clone());
            own
        };
        if self.boxes.greeted.as_deref() != Some(agent) {
            self.boxes.greeted = Some(agent.to_owned());
            if !is_compact(window) && !Pointer::of(cx).is_finger() {
                own.update(cx, |own, cx| own.focus(window, cx));
            }
        }
    }

    fn shown_box(&self) -> Option<Entity<MessageBox>> {
        self.boxes.all.get(&self.shown_agent()?).cloned()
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
        own.update(cx, |own, cx| {
            if stops {
                own.stop(window, cx);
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
            BoxEvent::Changed => self.keep_draft(agent, cx),
            BoxEvent::Send { text, when } => {
                if *when != When::Later {
                    self.go_to_end(agent, cx);
                }
                let answer = self.daemon.send(agent, text.clone(), *when);
                self.answer(agent, answer, window, cx, |own, result, _, window, cx| {
                    let result = result.map_err(|why| describe(&why));
                    own.sent(result, window, cx);
                });
            }
            BoxEvent::Stop => {
                let answer = self.daemon.stop(agent);
                self.answer(agent, answer, window, cx, |own, result, _, _, cx| {
                    if let Err(why) = result {
                        own.fail(why.to_string(), cx);
                    }
                });
            }
            BoxEvent::Choose(choice) => {
                let answer = self.daemon.choose(agent, choice.clone());
                self.answer(agent, answer, window, cx, |own, result, _, _, cx| {
                    match result {
                        // There is no place yet for what is only good to know.
                        Ok(Some(notice)) if notice.tone != Tone::Info => own.fail(notice.text, cx),
                        Ok(_) => {}
                        Err(why) => own.fail(why.to_string(), cx),
                    }
                });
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
                self.answer(agent, answer, window, cx, |own, result, _, window, cx| {
                    let Some(text) = taken_back(own, result, cx) else {
                        return;
                    };
                    own.replace(&text, window, cx);
                    own.focus(window, cx);
                });
            }
            BoxEvent::Cancel(message) => {
                let answer = self.daemon.withdraw(agent, message, true);
                self.answer(agent, answer, window, cx, |own, result, _, _, cx| {
                    taken_back(own, result, cx);
                });
            }
            BoxEvent::SendNow(message) => {
                // There are no settings yet, so it never interrupts.
                let steers = ActiveTurnBehavior::Steer;
                let answer = self.daemon.send_now(agent, message, steers);
                self.answer(
                    agent,
                    answer,
                    window,
                    cx,
                    |own, result, came, _, cx| match result {
                        Ok(is_sent) => *came = is_sent,
                        Err(why) => own.fail(describe(&why), cx),
                    },
                );
            }
            BoxEvent::RetryQueue => self.daemon.retry_queue(agent),
        }
    }

    /// Lets `take` tell the box what the daemon said. If it sets the flag, the chat goes to its end,
    /// where a message has come.
    fn answer<T: 'static>(
        &self,
        agent: &str,
        answer: Answer<T>,
        window: &Window,
        cx: &Context<Self>,
        take: impl FnOnce(
            &mut MessageBox,
            Result<T, Failure>,
            &mut bool,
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
                let mut came = false;
                own.update(cx, |own, cx| take(own, result, &mut came, window, cx));
                if came {
                    screens.go_to_end(&agent, cx);
                }
            });
        })
        .detach();
    }

    fn go_to_end(&self, agent: &str, cx: &mut Context<Self>) {
        if let Some(chat) = self.chats.get(agent) {
            chat.update(cx, |chat, cx| chat.go_to_end(cx));
        }
    }

    fn keep_draft(&mut self, agent: &str, cx: &mut Context<Self>) {
        let (Some(own), Some(host)) = (self.boxes.all.get(agent), &self.told.host) else {
            return;
        };
        let now = Timestamp::now().as_duration().unsigned_abs();
        let text = own.read(cx).text(cx);
        self.boxes.drafts.edit(host, agent, text, now);
        self.boxes._save = Some(cx.spawn(async move |screens, cx| {
            cx.background_executor().timer(REST).await;
            let _ = screens.update(cx, |screens, cx| {
                storage(cx).write(Drafts::NAME, &screens.boxes.drafts.write());
            });
        }));
    }

    /// The box, at its place below the chat.
    pub(crate) fn draw_box(&self, agent: &str, window: &Window) -> Option<impl IntoElement> {
        let own = self.boxes.all.get(agent)?.clone();
        let insets = window.insets();
        let below = if insets.ime.bottom > px(0.) {
            insets.ime.bottom + SPACE
        } else {
            insets.safe_area.bottom.max(SPACE)
        };
        let dock = div()
            .w_full()
            .min_h_0()
            .px(SPACE)
            .pb(below)
            .flex()
            .justify_center()
            .child(div().w_full().min_h_0().max_w(WIDEST).flex().child(own));
        Some(dock)
    }
}

/// The text of a message that does not wait any more. Otherwise the box says why it still does.
fn taken_back(
    own: &mut MessageBox,
    result: Result<Withdrawn, Failure>,
    cx: &mut Context<MessageBox>,
) -> Option<String> {
    match result {
        Ok(Withdrawn::Text(text)) => return Some(text),
        Ok(Withdrawn::Busy) => {}
        Ok(Withdrawn::TooLate) => own.fail("Message is already sending".into(), cx),
        Err(why) => own.fail(describe(&why), cx),
    }
    None
}
