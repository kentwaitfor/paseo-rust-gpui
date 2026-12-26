//! When the user has seen that an agent is done.

use std::collections::BTreeSet;

use gpui::{App, Context, MouseButton, MouseDownEvent, Window};
use paseo_client::chats::Status;
use paseo_client::questions::Failure;
use paseo_protocol::AgentSnapshotPayloadAttentionReason as Reason;
use paseo_ui::toast::{self, Toast};
use paseo_workspaces::AgentKey;

use crate::Screens;

/// It counts as seen when the user comes to its chat or does something there, but not when it ends
/// while they only look at it.
#[derive(Debug, Default)]
pub(crate) struct Attention {
    /// The agent whose chat is in front of the user.
    seen: Option<AgentKey>,
    /// They came to it or did something there, and it was not looked at yet what that means.
    is_new: bool,
    /// The daemon is being told of these.
    on_their_way: BTreeSet<AgentKey>,
}

impl Attention {
    /// The user did something in the chat that is in front of them, or chose it again.
    pub(crate) fn focus(&mut self) {
        self.is_new = self.seen.is_some();
    }

    /// Whether to tell the daemon now. Then [`Self::answered`] has to follow. `is_ready` once it
    /// and the client agree on what is in the chat.
    fn follow(&mut self, seen: Option<&AgentKey>, is_ready: bool, is_wanted: bool) -> bool {
        if self.seen.as_ref() != seen {
            self.seen = seen.cloned();
            self.is_new = seen.is_some();
        }
        let is_new = is_ready && std::mem::take(&mut self.is_new);
        let told = self.seen.clone().filter(|_| is_new && is_wanted);
        told.is_some_and(|agent| self.on_their_way.insert(agent))
    }

    fn answered(&mut self, agent: &AgentKey) {
        self.on_their_way.remove(agent);
    }
}

impl Screens {
    /// The user did something in the chat of this agent.
    pub(crate) fn focus_chat(&mut self, agent: &AgentKey, window: &Window, cx: &Context<Self>) {
        let is_front = self.focused_agent().as_ref() == Some(agent);
        if is_front || self.agent_beside().as_ref() == Some(agent) {
            match is_front {
                true => self.attention.focus(),
                false => self.attention_beside.focus(),
            }
            self.clear_attention(window, cx);
        }
    }

    /// For a press anywhere in the chat of this agent.
    pub(crate) fn hear_press(
        agent: AgentKey,
        cx: &Context<Self>,
    ) -> impl Fn(&MouseDownEvent, &mut Window, &mut App) + 'static {
        cx.listener(move |screens, event: &MouseDownEvent, window, cx| {
            if event.button == MouseButton::Left {
                screens.focus_chat(&agent, window, cx);
            }
        })
    }

    /// The one that the user is with, if the daemon has it.
    fn focused_agent(&self) -> Option<AgentKey> {
        self.front_key()?.agent().filter(|_| self.is_here())
    }

    /// The one in the explorer.
    fn agent_beside(&self) -> Option<AgentKey> {
        self.explorer_key()?.agent().filter(|_| self.is_here())
    }

    pub(crate) fn clear_attention(&mut self, window: &Window, cx: &Context<Self>) {
        let (front, beside) = (self.focused_agent(), self.agent_beside());
        self.clear_attention_of(front, |own| &mut own.attention, window, cx);
        self.clear_attention_of(beside, |own| &mut own.attention_beside, window, cx);
    }

    fn clear_attention_of(
        &mut self,
        seen: Option<AgentKey>,
        attention: fn(&mut Self) -> &mut Attention,
        window: &Window,
        cx: &Context<Self>,
    ) {
        let seen = seen.filter(|_| window.is_window_active());
        let agent = seen.as_ref().and_then(|key| self.agent(key));
        let chat = seen.as_ref().and_then(|key| self.chat_of(key));
        let told = seen.as_ref().map(|key| self.hosts.told(key.host()));
        let is_ready = agent.is_some()
            && told.is_some_and(|told| told.is_connected)
            && chat.is_some_and(|chat| chat.status == Status::Ready);
        let is_wanted = agent.is_some_and(|agent| {
            let reason = agent.said.attention_reason.as_ref();
            let reason = reason.and_then(Option::as_ref);
            let is_question = reason.is_some_and(|reason| *reason == Reason::Permission);
            agent.said.requires_attention == Some(true) && !is_question
        });
        let clears = attention(self).follow(seen.as_ref(), is_ready, is_wanted);
        if let Some(agent) = seen.filter(|_| clears) {
            self.tell_seen(agent, attention, window, cx);
        }
    }

    fn tell_seen(
        &self,
        agent: AgentKey,
        attention: fn(&mut Self) -> &mut Attention,
        window: &Window,
        cx: &Context<Self>,
    ) {
        let Some((daemon, id)) = self.hosts.daemon_of(&agent) else {
            return;
        };
        let answer = daemon.clear_attention(id);
        cx.spawn_in(window, async move |screens, cx| {
            let result = answer.await;
            // The app may be closing.
            let _ = screens.update_in(cx, |screens, _, cx| {
                attention(screens).answered(&agent);
                if let Err(why) = result {
                    complain(&why, cx);
                }
            });
        })
        .detach();
    }
}

/// The chat itself shows that the connection is gone.
fn complain(why: &Failure, cx: &mut App) {
    if !matches!(why, Failure::Lost { .. }) {
        toast::show(Toast::error(why.to_string()), cx);
    }
}

#[cfg(test)]
mod tests {
    use paseo_workspaces::{AgentId, HostId};

    use super::*;

    const READY: bool = true;
    const DONE: bool = true;

    fn agent(id: &str) -> AgentKey {
        AgentKey::new(HostId("host".into()), AgentId::new(id))
    }

    #[test]
    fn it_is_seen_once_when_the_user_comes() {
        let mut attention = Attention::default();
        assert!(
            !attention.follow(Some(&agent("a")), false, DONE),
            "not ready"
        );
        assert!(attention.follow(Some(&agent("a")), READY, DONE));
        attention.answered(&agent("a"));
        assert!(
            !attention.follow(Some(&agent("a")), READY, DONE),
            "said already"
        );
        assert!(!attention.follow(None, READY, false));
        assert!(
            attention.follow(Some(&agent("a")), READY, DONE),
            "came back"
        );
    }

    #[test]
    fn what_ends_in_front_of_the_user_stays_until_they_do_something() {
        let mut attention = Attention::default();
        assert!(!attention.follow(Some(&agent("a")), READY, false));
        assert!(!attention.follow(Some(&agent("a")), READY, DONE));
        attention.focus();
        assert!(attention.follow(Some(&agent("a")), READY, DONE));
        assert!(attention.follow(Some(&agent("b")), READY, DONE));
    }

    #[test]
    fn a_new_connection_is_nothing_that_the_user_did() {
        let mut attention = Attention::default();
        assert!(!attention.follow(Some(&agent("a")), READY, false));
        assert!(!attention.follow(Some(&agent("a")), READY, DONE));
        assert!(!attention.follow(Some(&agent("a")), false, DONE));
        assert!(!attention.follow(Some(&agent("a")), READY, DONE));
    }

    #[test]
    fn it_waits_until_the_chat_is_up_to_date() {
        let mut attention = Attention::default();
        assert!(!attention.follow(Some(&agent("a")), READY, false));
        attention.focus();
        assert!(!attention.follow(Some(&agent("a")), false, DONE));
        assert!(attention.follow(Some(&agent("a")), READY, DONE));
    }

    #[test]
    fn who_left_before_that_has_not_seen_it() {
        let mut attention = Attention::default();
        assert!(!attention.follow(Some(&agent("a")), false, false));
        assert!(!attention.follow(None, READY, DONE));
        attention.focus();
        assert!(!attention.follow(None, READY, DONE));
    }

    #[test]
    fn the_daemon_is_told_once_at_a_time() {
        let mut attention = Attention::default();
        assert!(attention.follow(Some(&agent("a")), READY, DONE));
        attention.focus();
        assert!(!attention.follow(Some(&agent("a")), READY, DONE));
        attention.answered(&agent("a"));
        assert!(!attention.follow(Some(&agent("a")), READY, DONE));
        attention.focus();
        assert!(
            attention.follow(Some(&agent("a")), READY, DONE),
            "tried again"
        );
    }
}
