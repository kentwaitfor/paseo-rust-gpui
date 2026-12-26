//! Everything about the pull request of one workspace.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use gpui::prelude::*;
use gpui::{
    AnyElement, ClipboardItem, Context, Entity, EventEmitter, Subscription, Window, div, px,
};
use paseo_protocol::{CheckoutCheckDetails, CheckoutCheckDetailsPipelineStagesItem as Stage};
use paseo_pull_request::{
    Check, CheckKey, Entry, Folds, ForChat, Kind, Message, Number, PullRequest, Thread, entries,
};
use paseo_ui::content::{Markdown, Selection};
use paseo_ui::control::Press;
use paseo_ui::icon::Icon;
use paseo_ui::menu::{Item, Menu, MenuEvent, Opens};
use paseo_ui::theme::icon;

use crate::activity::counts;
use crate::names;
use crate::parts::Look;
use crate::split::Split;
use crate::texts::{Pressed, Texts};
use crate::waiting;

/// What there is to show.
#[derive(Debug, Clone, Default)]
pub enum Shown {
    /// There is no pull request.
    #[default]
    Nothing,
    Loading,
    Failed,
    Request {
        request: Arc<PullRequest>,
        /// The messages are not there yet.
        waits_for_messages: bool,
    },
}

/// The jobs of a pipeline.
#[derive(Debug, Clone, Default)]
pub enum Jobs {
    /// Nobody asked for them, or there is no pipeline any more.
    #[default]
    Nothing,
    Loading,
    Known(Vec<Stage>),
    Failed,
}

#[derive(Debug, Clone, Default)]
pub struct Told {
    pub shown: Shown,
    /// Whether it is reading everything again. `None` if the daemon can't do that.
    pub refreshes: Option<bool>,
    /// `None` if the daemon knows no pipelines. Then the checks are shown.
    pub jobs: Option<Jobs>,
    /// There is an agent that parts of it can be given to.
    pub takes_chat: bool,
    /// The daemon can tell more about a check.
    pub explains_checks: bool,
}

/// What the owner of a panel has to do.
#[derive(Debug, Clone, PartialEq)]
pub enum PanelEvent {
    /// Open this address, which is one of the web.
    Open(String),
    Refresh,
    /// The checks are shown now, or not any more. Only while they are, somebody needs the jobs.
    ShowsChecks(bool),
    /// Tell more about it, with [`Panel::explain`]. The panel waits for it.
    Explain(Check),
    /// Add them to the next message for the agent.
    Add(Vec<ForChat>),
}

/// What a menu or a button is about.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Subject {
    Message(Message),
    Thread(Thread),
}

impl Subject {
    fn id(&self) -> &str {
        match self {
            Self::Message(message) => &message.id,
            Self::Thread(thread) => &thread.id,
        }
    }

    fn url(&self) -> &str {
        match self {
            Self::Message(message) => &message.url,
            Self::Thread(thread) => &thread.root.url,
        }
    }

    fn for_chat(&self, request: &PullRequest) -> Option<ForChat> {
        match self {
            Self::Message(message) => request.message_for_chat(message),
            Self::Thread(thread) => request.thread_for_chat(thread),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Action {
    Add,
    Copy,
    Open,
}

pub struct Panel {
    pub(crate) told: Told,
    entries: Vec<Entry>,
    pub(crate) shows_checks: bool,
    pub(crate) folded_checks: HashSet<Kind>,
    shows_activity: bool,
    pub(crate) folds: Folds,
    /// The checks that somebody wants to give to an agent, until more is known about them.
    pub(crate) asked: HashMap<CheckKey, (Arc<PullRequest>, Check)>,
    texts: Entity<Texts>,
    menu: Entity<Menu<Action>>,
    /// What the menu is about, also while it closes.
    subject: Option<Subject>,
    pub(crate) split: Split,
    _subscriptions: [Subscription; 2],
}

impl EventEmitter<PanelEvent> for Panel {}

/// Ids that are there twice, or not at all with older daemons, would mix up what is folded.
fn with_own_ids(messages: &[Message]) -> Vec<Message> {
    let mut seen = HashSet::new();
    let own = |message: &Message| {
        let mut message = message.clone();
        let id = message.id.clone();
        for again in 2.. {
            if seen.insert(message.id.clone()) {
                break;
            }
            message.id = format!("{id}#{again}");
        }
        message
    };
    messages.iter().map(own).collect()
}

fn is_web(url: &str) -> bool {
    let start = url.trim().split_once("://").map(|(scheme, _)| scheme);
    start.is_some_and(|scheme| {
        ["http", "https"]
            .iter()
            .any(|one| scheme.eq_ignore_ascii_case(one))
    })
}

impl Panel {
    pub fn new(_: &mut Window, cx: &mut Context<Self>) -> Self {
        let texts = cx.new(Texts::new);
        let menu = cx.new(|cx| Menu::new(names::MENU, Opens::BelowAtEnd, cx).width(px(200.)));
        let subscriptions = [
            cx.subscribe(&texts, |_, _, Pressed(url), cx| Self::open(url, cx)),
            cx.subscribe(&menu, |panel, _, event, cx| match event {
                MenuEvent::Chosen(action) => panel.act(*action, cx),
                MenuEvent::Opened | MenuEvent::Closed => cx.notify(),
            }),
        ];
        Self {
            told: Told::default(),
            entries: vec![],
            shows_checks: true,
            folded_checks: HashSet::new(),
            shows_activity: true,
            folds: Folds::default(),
            asked: HashMap::new(),
            texts,
            menu,
            subject: None,
            split: Split::new(),
            _subscriptions: subscriptions,
        }
    }

    /// Shows what the daemon told. It can be called at every change.
    pub fn tell(&mut self, told: Told, cx: &mut Context<Self>) {
        self.entries = match &told.shown {
            Shown::Request { request, .. } => entries(&with_own_ids(&request.messages)),
            _ => vec![],
        };
        self.told = told;
        cx.notify();
    }

    /// The answer to [`PanelEvent::Explain`], or `None` if there is none. The check goes to the
    /// agent either way.
    pub fn explain(
        &mut self,
        check: &CheckKey,
        details: Option<&CheckoutCheckDetails>,
        cx: &mut Context<Self>,
    ) {
        if let Some((request, check)) = self.asked.remove(check) {
            let part = request.check_for_chat(&check, details);
            cx.emit(PanelEvent::Add(vec![part]));
            cx.notify();
        }
    }

    pub const fn shows_checks(&self) -> bool {
        self.shows_checks
    }

    const fn request(&self) -> Option<&Arc<PullRequest>> {
        match &self.told.shown {
            Shown::Request { request, .. } => Some(request),
            _ => None,
        }
    }

    fn open(url: &str, cx: &mut Context<Self>) {
        if is_web(url) {
            cx.emit(PanelEvent::Open(url.to_owned()));
        }
    }

    pub(crate) fn opens(&self, url: &str, cx: &Context<Self>) -> Press {
        let url = url.to_owned();
        Box::new(cx.listener(move |_, _, _, cx| Self::open(&url, cx)))
    }

    pub(crate) fn adds(&self, subject: Subject, cx: &Context<Self>) -> Press {
        Box::new(cx.listener(move |panel, _, _, cx| {
            cx.stop_propagation();
            panel.add(&subject, cx);
        }))
    }

    fn add(&self, subject: &Subject, cx: &mut Context<Self>) {
        let part = self.request().and_then(|request| subject.for_chat(request));
        if let Some(part) = part {
            cx.emit(PanelEvent::Add(vec![part]));
        }
    }

    fn add_all(&self, cx: &mut Context<Self>) {
        if let Some(request) = self.request() {
            cx.emit(PanelEvent::Add(request.all_for_chat()));
        }
    }

    pub(crate) fn add_check(&mut self, of: Number, check: &Check, cx: &mut Context<Self>) {
        let request = self.request().filter(|request| request.number == of);
        let Some(request) = request.cloned() else {
            return;
        };
        let can_ask = self.told.explains_checks
            && check.runs.is_known()
            && request.owner.is_some()
            && request.repository.is_some();
        self.asked.insert(check.key(), (request, check.clone()));
        if can_ask {
            cx.emit(PanelEvent::Explain(check.clone()));
            cx.notify();
        } else {
            self.explain(&check.key(), None, cx);
        }
    }

    pub(crate) fn toggle_checks(&mut self, cx: &mut Context<Self>) {
        self.shows_checks = !self.shows_checks;
        cx.emit(PanelEvent::ShowsChecks(self.shows_checks));
        cx.notify();
    }

    pub(crate) fn texts_of(
        &self,
        message: &Message,
        cx: &Context<Self>,
    ) -> Option<Entity<Markdown>> {
        self.texts.read(cx).get(message)
    }

    pub(crate) fn selection<'a>(&self, cx: &'a Context<Self>) -> &'a Entity<Selection> {
        self.texts.read(cx).selection()
    }

    pub(crate) fn menu_is_open(&self, subject: &Subject, cx: &Context<Self>) -> bool {
        self.menu_of(subject).is_some() && self.menu.read(cx).is_open()
    }

    pub(crate) fn menu_of(&self, subject: &Subject) -> Option<Entity<impl Render + use<>>> {
        let is_about = self
            .subject
            .as_ref()
            .is_some_and(|one| one.id() == subject.id());
        is_about.then(|| self.menu.clone())
    }

    pub(crate) fn open_menu(
        &mut self,
        subject: Subject,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(request) = self.request() else {
            return;
        };
        let (can_add, can_copy) = match &subject {
            Subject::Message(message) => (
                self.told.takes_chat && message.is_for_chat(),
                message.has_body(),
            ),
            Subject::Thread(_) => (false, false),
        };
        let open = format!("Open on {}", request.forge.name());
        let item = |name, label: String, drawing, action| {
            Item::new(name, label, action)
                .icon_of(drawing, icon::SM)
                .into()
        };
        let add = || {
            let icon = Icon::MessageSquarePlus;
            item(names::MENU_CHAT, "Add to chat".into(), icon, Action::Add)
        };
        let copy = || item(names::MENU_COPY, "Copy".into(), Icon::Copy, Action::Copy);
        let mut entries = vec![];
        entries.extend(can_add.then(add));
        entries.extend(can_copy.then(copy));
        entries.push(item(
            names::MENU_OPEN,
            open,
            Icon::ExternalLink,
            Action::Open,
        ));
        self.subject = Some(subject);
        self.menu.update(cx, |menu, cx| {
            menu.show(entries, cx);
            menu.toggle(window, cx);
        });
        cx.notify();
    }

    fn act(&self, action: Action, cx: &mut Context<Self>) {
        let Some(subject) = &self.subject else {
            return;
        };
        match (action, subject) {
            (Action::Add, _) => self.add(subject, cx),
            (Action::Copy, Subject::Message(message)) => {
                cx.write_to_clipboard(ClipboardItem::new_string(message.body.clone()));
            }
            (Action::Copy, Subject::Thread(_)) => {}
            (Action::Open, _) => Self::open(subject.url(), cx),
        }
    }

    /// The messages whose text can be seen, from the first to the last.
    fn seen(&self, request: Number) -> Vec<Message> {
        let of_thread = |thread: &Thread| {
            let is_folded = self.folds.is_thread_folded(request, thread);
            let messages = thread.messages().filter(move |_| !is_folded);
            messages.cloned().collect::<Vec<_>>()
        };
        let mut seen = vec![];
        for entry in &self.entries {
            if let Entry::Thread(thread) = entry {
                seen.extend(of_thread(thread));
                continue;
            }
            if self.folds.is_folded(request, entry) {
                continue;
            }
            match entry {
                Entry::Single(message) => seen.push(message.clone()),
                Entry::Review { review, threads } => {
                    seen.push(review.clone());
                    seen.extend(threads.iter().flat_map(of_thread));
                }
                Entry::Thread(_) => {}
            }
        }
        seen.retain(Message::has_body);
        seen
    }

    fn draw_activity(
        &self,
        request: &PullRequest,
        waits: bool,
        look: &Look,
        cx: &Context<Self>,
    ) -> AnyElement {
        let has_some = !self.entries.is_empty();
        let add_all = (has_some && self.told.takes_chat).then(|| {
            let press = cx.listener(|panel, _, _, cx| panel.add_all(cx));
            let named = (names::ADD_ALL, "Add all to chat");
            let button = look.button(named, Icon::MessageSquarePlus, false);
            let button = button.disabled(waits).on_click(Box::new(press));
            let row = div().flex().items_center().min_h_7().pr_3().pb_2();
            row.child(button)
        });
        let body = div().pb_3().children(add_all);
        let body = if waits {
            body.child(waiting::activity(look.theme))
        } else if has_some {
            let entries = self.entries.iter();
            body.children(entries.map(|entry| self.draw_entry(request.number, entry, look, cx)))
        } else {
            body.child(look.says(names::NO_ACTIVITY, "No activity yet"))
        };
        body.into_any_element()
    }
}

impl Render for Panel {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let (request, waits) = match &self.told.shown {
            Shown::Request {
                request,
                waits_for_messages,
            } => (request.clone(), *waits_for_messages),
            other => {
                let look = Look::of(window, cx);
                return match other {
                    Shown::Loading => Self::draw_loading(&look).into_any_element(),
                    Shown::Failed => Self::draw_failure(&look, cx).into_any_element(),
                    _ => Self::draw_nothing(&look, window).into_any_element(),
                };
            }
        };
        let seen = match self.shows_activity && !waits {
            true => self.seen(request.number),
            false => vec![],
        };
        self.texts
            .update(cx, |texts, cx| texts.write(seen.iter(), window, cx));
        let look = Look::of(window, cx);
        let pipeline = request.pipeline.as_ref().zip(self.told.jobs.as_ref());
        let upper = [
            self.draw_toolbar(&request, &look, cx),
            self.draw_header(&request, &look, cx),
            match pipeline {
                Some((pipeline, jobs)) => self.draw_pipeline(pipeline, jobs, &look, cx),
                None => self.draw_checks(&request, &look, cx),
            },
        ];
        let toggle = cx.listener(|panel, _, _, cx| {
            panel.shows_activity = !panel.shows_activity;
            cx.notify();
        });
        let title = (names::ACTIVITY, "Activity");
        let summary = counts(&request.messages, &look);
        let header = look
            .section(title, self.shows_activity, summary)
            .on_click(Box::new(toggle))
            .into_any_element();
        let lower = self
            .shows_activity
            .then(|| self.draw_activity(&request, waits, &look, cx));
        self.draw_split(upper, header, lower, cx).into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::is_web;

    #[test]
    fn only_addresses_of_the_web_are_opened() {
        assert!(is_web("https://example.com/a"));
        assert!(is_web("HTTP://example.com"));
        assert!(!is_web("file:///etc/hosts"));
        assert!(!is_web("javascript:alert(1)"));
        assert!(!is_web(""));
    }
}
