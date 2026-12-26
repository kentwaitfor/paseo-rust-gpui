//! What a chat says while it is behind the daemon: that it waits for the connection or for the newest
//! messages, or that these did not come.

use gpui::prelude::*;
use gpui::{Context, Window, div, px};
use paseo_client::chats::{ShownChat, Status};
use paseo_ui::control::Press;
use paseo_ui::font::line_height;
use paseo_ui::names::Named;
use paseo_ui::theme::{ActiveTheme, radius};
use paseo_ui::toast::{Notice, Toast};
use paseo_workspaces::AgentKey;

use crate::screens::Screens;
use crate::{names, waiting};

/// How far a chat that is to see already is behind the daemon.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Sync {
    /// Or it says nothing yet, because the check is quick as a rule.
    Current,
    Reconnecting,
    Updating,
    Failed,
    /// It failed, and the user asked for it again.
    Retrying,
}

impl Sync {
    /// Nothing new comes for an archived agent, so its chat doesn't tell about waiting.
    fn of(status: &Status, is_connected: bool, is_archived: bool) -> Self {
        match status {
            Status::Failed(_) if is_connected || is_archived => Self::Failed,
            Status::Retrying(_) if is_connected || is_archived => Self::Retrying,
            _ if is_archived => Self::Current,
            _ if !is_connected => Self::Reconnecting,
            Status::Reattaching => Self::Reconnecting,
            Status::Pending => Self::Updating,
            _ => Self::Current,
        }
    }
}

/// Something of it was there before this check: a page of the daemon, or what the device kept.
fn was_there(chat: &ShownChat) -> bool {
    (chat.open.as_ref()).is_some_and(|open| open.is_synced || !open.chat.rows.settled.is_empty())
}

impl Screens {
    fn syncing(&self, agent: &AgentKey) -> Sync {
        let Some(chat) = self.chat_of(agent) else {
            return Sync::Current;
        };
        let archived =
            (self.agent(agent)).and_then(|agent| agent.said.archived_at.iter().flatten().next());
        let is_archived = archived.is_some();
        let is_connected = self.hosts.told(agent.host()).is_connected;
        match Sync::of(&chat.status, is_connected, is_archived) {
            // The rows of a new chat are only what happened since.
            Sync::Updating if !was_there(chat) => Sync::Current,
            sync => sync,
        }
    }

    pub(crate) fn show_syncing(&mut self, cx: &mut Context<Self>) {
        let mut seen = self.seen_agents();
        seen.retain(|agent| self.chats.contains_key(agent));
        self.notices.retain(|agent, _| seen.contains(agent));
        for agent in seen {
            let says = match self.syncing(&agent) {
                Sync::Reconnecting => Some(Toast::busy("Reconnecting").named(names::RECONNECTING)),
                Sync::Updating => Some(Toast::busy("Updating messages").named(names::UPDATING)),
                _ => None,
            };
            let notice = self.notices.entry(agent);
            let notice = notice.or_insert_with(|| cx.new(Notice::new));
            notice.update(cx, |notice, cx| notice.say(says, cx));
        }
    }

    /// Between the chat and the box.
    pub(crate) fn draw_not_updated(
        &self,
        agent: &AgentKey,
        window: &Window,
        cx: &Context<Self>,
    ) -> Option<impl IntoElement> {
        let is_retrying = match self.syncing(agent) {
            Sync::Failed => false,
            Sync::Retrying => true,
            _ => return None,
        };
        let theme = cx.theme();
        let base = theme.font_sizes.base;
        let sides = self.boxes.sides(agent);
        let (daemon, agent) = (self.hosts.daemon(agent.host())?.clone(), agent.clone());
        let retry: Press = Box::new(move |_, _, _| daemon.retry(agent.id()));
        let label = if is_retrying { "Retrying…" } else { "Retry" };
        let button = waiting::button(names::UPDATE_AGAIN, label, window, cx);
        let card = div()
            .named(names::NOT_UPDATED)
            .w_full()
            .max_w(cx.theme().content_width)
            .flex()
            .items_center()
            .justify_center()
            .gap_3()
            .py_2()
            .px_4()
            .rounded(radius::XL2)
            .border_1()
            .border_color(theme.colors.signals.status_danger)
            .bg(theme.colors.surface1)
            .text_size(base)
            .line_height(line_height(base, window))
            .text_color(theme.colors.foreground_muted)
            .child("Couldn't refresh agent history.")
            .child(button.disabled(is_retrying).on_click(retry));
        Some(
            div()
                .flex_none()
                .w_full()
                .pl(sides.left)
                .pr(sides.right)
                .pt(px(8.))
                .flex()
                .justify_center()
                .child(card),
        )
    }
}
