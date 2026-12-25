//! The pane of a subagent that a provider runs inside of an agent. It shows what the subagent said
//! and did, and nobody can write to it.

use std::rc::Rc;
use std::sync::Arc;

use gpui::prelude::*;
use gpui::{AnyElement, App, Context, Entity, Window, div};
use paseo_chat_view::{ChatEvent, ChatView, Feed, Forks};
use paseo_client::chats::{Activity, OpenChat};
use paseo_client::subagents::SubagentKey;
use paseo_protocol::{
    ProviderSubagentDescriptorPayload as Said, ProviderSubagentDescriptorPayloadStatus as Working,
};
use paseo_ui::control::Press;
use paseo_ui::font::lines;
use paseo_ui::names::Named;
use paseo_ui::theme::ActiveTheme;
use paseo_workspaces::subagents::{Parent, name_of};
use paseo_workspaces::{State, Subject};
use paseo_workspaces_view::{Callout, callout, subtitle};

use crate::names;
use crate::screens::Screens;

impl Screens {
    pub(crate) fn open_subagents(&self) -> impl Iterator<Item = &SubagentKey> {
        let open = self.tabs.values().flat_map(|tabs| tabs.open());
        open.filter_map(|open| match open {
            Subject::Subagent(key) => Some(key),
            Subject::Agent(_) | Subject::Terminal(_) | Subject::Draft(_) | Subject::File(_) => None,
        })
    }

    pub(crate) fn shown_subagent(&self) -> Option<SubagentKey> {
        match self.shown_tab()? {
            Subject::Subagent(key) => Some(key.clone()),
            Subject::Agent(_) | Subject::Terminal(_) | Subject::Draft(_) | Subject::File(_) => None,
        }
    }

    /// An older daemon has no history of them. As long as it is away, nobody knows.
    fn lacks_subagents(&self) -> bool {
        self.told.host.is_some() && !self.told.shows_subagents
    }

    /// The chat that is to see gets what is new, and those without a tab go.
    pub(crate) fn show_subagent(&mut self, window: &Window, cx: &mut Context<Self>) {
        let open: Vec<_> = self.open_subagents().cloned().collect();
        self.subagents.chats.retain(|key, _| open.contains(key));
        let shown = self.shown_subagent();
        let viewed = shown
            .clone()
            .filter(|_| self.is_here() && !self.lacks_subagents());
        if self.subagents.viewed != viewed {
            self.daemon.view_subagent(viewed.as_ref());
            self.subagents.viewed = viewed;
        }
        let Some(key) = shown.filter(|_| !self.lacks_subagents()) else {
            return;
        };
        let feed = self.feed_of_subagent(&key);
        let has_children = !self.rows_of(&parent_of(&key)).is_empty();
        if let Some(view) = self.subagents.chats.get(&key) {
            view.update(cx, |view, cx| {
                view.show(feed, cx);
                view.set_bar(has_children, cx);
            });
            return;
        }
        let clock = self.clock.clone();
        let album = self.album.clone();
        let view = cx.new(|cx| {
            let mut view = ChatView::new(feed, album, move |cx| clock(cx), cx);
            view.set_bar(has_children, cx);
            view
        });
        let own = key.clone();
        cx.subscribe_in(
            &view,
            window,
            move |screens, view, event, window, cx| match event {
                ChatEvent::LoadOlder => screens.daemon.load_older_of_subagent(&own),
                ChatEvent::Enlarge(picture) => screens.enlarge(picture.clone(), window, cx),
                ChatEvent::OpenFile(_) | ChatEvent::OpenFound(_) | ChatEvent::LookUp(_) => {
                    screens.hear_links(view, event, cx);
                }
                // These are only for the chats of agents.
                ChatEvent::WriteCommand(_)
                | ChatEvent::Answer { .. }
                | ChatEvent::LoadEnd
                | ChatEvent::Rewind { .. }
                | ChatEvent::Fork { .. }
                | ChatEvent::ListPrompts(_)
                | ChatEvent::Jump(_) => {}
                // The original asks for a chat that the daemon does not have.
                ChatEvent::Search { run, .. } => {
                    view.update(cx, |view, cx| view.found(*run, None, cx));
                }
                ChatEvent::OpenPage(url) => cx.open_url(url),
                ChatEvent::OpenAgent(sender) => screens.open_sender(sender, window, cx),
            },
        )
        .detach();
        self.subagents.chats.insert(key, view);
    }

    fn said_of(&self, key: &SubagentKey) -> Option<&Said> {
        let subagent = self.subagents.shown.get(&key.agent, &key.id);
        subagent.map(|subagent| &subagent.said)
    }

    fn feed_of_subagent(&self, key: &SubagentKey) -> Feed {
        let said = self.said_of(key);
        let folder = said.and_then(|said| said.cwd.clone().flatten());
        let starter = || Some(self.agent(&key.agent)?.said.cwd.clone());
        let open = self.subagents.shown.chat(key).cloned();
        Feed {
            open: open.unwrap_or_else(nothing_yet),
            activity: Activity {
                is_working: said.is_some_and(|said| said.status == Working::Running),
                ..Activity::default()
            },
            waits_for_permission: false,
            approvals: Vec::new(),
            known: self.known(folder.or_else(starter), Vec::new()),
            has_outline: false,
            forks: Forks::Nowhere,
            rewinds: Rc::default(),
            shows: self.reading.shows,
        }
    }

    pub(crate) fn draw_subagent(
        &self,
        key: &SubagentKey,
        window: &Window,
        cx: &Context<Self>,
    ) -> AnyElement {
        if self.lacks_subagents() {
            return unsupported(window, cx);
        }
        let told = self.said_of(key).and_then(|said| said.subtitle.as_ref());
        let told = told.and_then(Option::as_deref).map(str::trim);
        let told = told.filter(|told| !told.is_empty());
        let agent = self.agent(&key.agent);
        let own = Callout {
            label: name_of(agent),
            provider: agent.map(|agent| agent.said.provider.clone()),
            state: agent.map(State::of),
        };
        let (screens, id) = (cx.weak_entity(), key.agent.clone());
        let open: Press = Box::new(move |_, window, cx| {
            // It is there, because somebody pressed something in it.
            let _ = screens.update(cx, |screens, cx| screens.open_agent(&id, window, cx));
        });
        let chat: Option<Entity<_>> = self.subagents.chats.get(key).cloned();
        div()
            .named(names::SUBAGENT)
            .size_full()
            .flex()
            .flex_col()
            .children(told.map(|told| subtitle(told.to_owned(), window, cx)))
            .child(
                div()
                    .relative()
                    .flex_1()
                    .min_h_0()
                    .children(chat)
                    .child(self.subagents.view.clone()),
            )
            .child(callout(own, open, window, cx))
            .into_any_element()
    }
}

fn parent_of(SubagentKey { agent, id }: &SubagentKey) -> Parent {
    let (agent, id) = (agent.clone(), id.clone());
    Parent::Subagent { agent, id }
}

/// The original shows the pane at once, and what is in it when it comes.
fn nothing_yet() -> Arc<OpenChat> {
    let mut open = OpenChat::default();
    open.is_synced = true;
    Arc::new(open)
}

fn unsupported(window: &Window, cx: &App) -> AnyElement {
    let theme = cx.theme();
    div()
        .named(names::SUBAGENT_UNSUPPORTED)
        .size_full()
        .p_6()
        .flex()
        .items_center()
        .justify_center()
        .text_center()
        .text_size(theme.font_sizes.base)
        .line_height(lines(window).0)
        .text_color(theme.colors.foreground_muted)
        .child("Update the host to use this.")
        .into_any_element()
}
