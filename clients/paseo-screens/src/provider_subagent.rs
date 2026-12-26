//! The pane of a subagent that a provider runs inside of an agent. It shows what the subagent said
//! and did, and nobody can write to it.

use std::collections::BTreeSet;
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
use paseo_workspaces::{AgentKey, TabSheet, WorkspaceKey};
use paseo_workspaces::{Folder, HostId, ParentKey, State, SubagentOnHost, Subject, TabKey};
use paseo_workspaces_view::{Callout, callout, names as of_view, subtitle};

use crate::names;
use crate::screens::Screens;

impl Screens {
    pub(crate) fn open_subagents(&self) -> impl Iterator<Item = SubagentOnHost> {
        let of = |workspace: &WorkspaceKey, open: &Subject| match open {
            Subject::Subagent(key) => Some(workspace.beside(key.clone())),
            _ => None,
        };
        let tabs = self.tabs.iter().flat_map(move |(workspace, tabs)| {
            let sheets = tabs.sheets().iter().map(TabSheet::subject);
            let open = tabs.paned().all().chain(sheets);
            open.filter_map(move |open| of(workspace, open))
        });
        tabs.chain(self.sheets.pages().filter_map(TabKey::subagent))
    }

    /// Those whose chats are to see.
    pub(crate) fn seen_subagents(&self) -> BTreeSet<SubagentOnHost> {
        let tabs = self.seen_tabs();
        tabs.iter().filter_map(TabKey::subagent).collect()
    }

    /// An older daemon has no history of them. As long as it is away, nobody knows.
    fn lacks_subagents(&self, host: &HostId) -> bool {
        self.hosts.knows(host) && !self.hosts.told(host).shows_subagents
    }

    /// The chats that are to see get what is new, and those without a tab go.
    pub(crate) fn show_subagent_chats(&mut self, window: &Window, cx: &mut Context<Self>) {
        let open: Vec<_> = self.open_subagents().collect();
        self.subagents.chats.retain(|key, _| open.contains(key));
        let mut seen = self.seen_subagents();
        seen.retain(|key| !self.lacks_subagents(key.host()));
        let viewed = seen.iter().filter(|key| self.hosts.knows(key.host()));
        let viewed: BTreeSet<_> = viewed.cloned().collect();
        if self.subagents.viewed != viewed {
            let before = std::mem::replace(&mut self.subagents.viewed, viewed.clone());
            self.hosts.tell_changed(&before, &viewed, |daemon, own| {
                daemon.view_subagents(own);
            });
        }
        for key in seen {
            self.show_subagent(key, window, cx);
        }
    }

    fn show_subagent(&mut self, key: SubagentOnHost, window: &Window, cx: &mut Context<Self>) {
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
        let album = self.album(Some(key.host()));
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
                ChatEvent::LoadOlder => {
                    if let Some((daemon, id)) = screens.hosts.daemon_of(&own) {
                        daemon.load_older_of_subagent(id);
                    }
                }
                ChatEvent::Enlarge(picture) => screens.enlarge(picture.clone(), window, cx),
                ChatEvent::OpenFile(_)
                | ChatEvent::OpenFound(_)
                | ChatEvent::LookUp(_)
                | ChatEvent::LinkMenu { .. } => {
                    screens.hear_links(view, event, window, cx);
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
                ChatEvent::OpenPage(url) => screens.follow_link(url, window, cx),
                ChatEvent::OpenAgent(sender) => screens.open_sender(sender, own.host(), window, cx),
            },
        )
        .detach();
        self.subagents.chats.insert(key, view);
    }

    fn said_of(&self, key: &SubagentOnHost) -> Option<&Said> {
        let SubagentKey { agent, id } = key.id();
        let subagent = self.hosts.at(key.host())?.subagents.get(agent, id);
        subagent.map(|subagent| &subagent.said)
    }

    fn feed_of_subagent(&self, key: &SubagentOnHost) -> Feed {
        let said = self.said_of(key);
        let folder = said.and_then(|said| said.cwd.clone().flatten());
        let folder = folder.map(|folder| key.beside(Folder::new(folder)));
        let starter = || self.folder_of(&key.agent());
        let open = self.hosts.at(key.host());
        let open = open.and_then(|own| own.subagents.chat(key.id())).cloned();
        Feed {
            open: open.unwrap_or_else(nothing_yet),
            activity: Activity {
                is_working: said.is_some_and(|said| said.status == Working::Running),
                ..Activity::default()
            },
            waits_for_permission: false,
            approvals: Vec::new(),
            known: self.known(key.host(), folder.or_else(starter), Vec::new()),
            has_outline: false,
            forks: Forks::Nowhere,
            rewinds: Rc::default(),
            shows: self.reading.shows,
        }
    }

    pub(crate) fn draw_subagent(
        &self,
        key: &SubagentOnHost,
        window: &Window,
        cx: &Context<Self>,
    ) -> AnyElement {
        if self.lacks_subagents(key.host()) {
            return unsupported(window, cx);
        }
        let told = self.said_of(key).and_then(|said| said.subtitle.as_ref());
        let told = told.and_then(Option::as_deref).map(str::trim);
        let told = told.filter(|told| !told.is_empty());
        let subject = Subject::Subagent(key.id().clone());
        let chat: Option<Entity<_>> = self.subagents.chats.get(key).cloned();
        div()
            .named(names::SUBAGENT)
            .size_full()
            .flex()
            .flex_col()
            .children(
                told.map(|told| subtitle(of_view::PANE_SUBTITLE, told.to_owned(), window, cx)),
            )
            .child(
                div()
                    .relative()
                    .flex_1()
                    .min_h_0()
                    .children(chat)
                    .children(self.track_of(&parent_of(key))),
            )
            .child(self.way_to(key.agent(), subject, window, cx))
            .into_any_element()
    }
}

impl Screens {
    /// The way back from `subject` to the agent that started it.
    pub(crate) fn way_to(
        &self,
        starter: AgentKey,
        subject: Subject,
        window: &Window,
        cx: &Context<Self>,
    ) -> impl IntoElement + use<> {
        let agent = self.agent(&starter);
        let own = Callout {
            label: name_of(agent),
            provider: agent.map(|agent| agent.said.provider.clone()),
            state: agent.map(State::of),
        };
        let screens = cx.weak_entity();
        let open: Press = Box::new(move |_, window, cx| {
            // It is there, because somebody pressed something in it.
            let _ = screens.update(cx, |screens, cx| {
                if !screens.leave_sheet(&subject, &starter, window, cx) {
                    screens.open_agent(&starter, window, cx);
                }
            });
        });
        callout(own, open, window, cx)
    }
}

fn parent_of(key: &SubagentOnHost) -> ParentKey {
    let SubagentKey { agent, id } = key.id().clone();
    key.beside(Parent::Subagent { agent, id })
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
