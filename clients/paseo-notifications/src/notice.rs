//! Which messages of a daemon become a notice, and what it says.

use std::collections::HashMap;

use paseo_client::chat::Time;
use paseo_protocol::{
    AgentAttentionRequiredMessagePayload as AgentSays,
    AgentAttentionRequiredMessagePayloadReason as AgentReason,
    PluginNotificationMessagePayload as PluginSays,
    TerminalAttentionRequiredPayload as TerminalSays,
    TerminalAttentionRequiredPayloadReason as TerminalReason,
};
use paseo_settings::{Happening, Notifications};
use serde_json::{Value, json, to_value};

use crate::destination::Destination;

#[derive(Debug, Clone, PartialEq)]
pub struct Notice {
    pub title: String,
    pub body: String,
    /// `None` if a click only brings the app to the front.
    pub opens: Option<Destination>,
}

impl Notice {
    /// What the button for trying it in the settings shows.
    pub fn for_trying() -> Self {
        Self {
            title: "Paseo notification test".into(),
            body: "If you can see this, desktop notifications work.".into(),
            opens: None,
        }
    }

    fn new(title: &str, body: &str, carried: &Value) -> Self {
        Self {
            title: title.into(),
            body: body.into(),
            opens: Destination::read(carried),
        }
    }
}

/// What the person has before them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Sight<'a> {
    /// The app is hidden, or another program has the focus.
    Elsewhere,
    /// The app has the focus. With the agent of this daemon that it shows.
    App(Option<&'a str>),
}

/// Makes the notices of one daemon. Keep it for as long as the app knows the daemon, also over
/// new connections.
///
/// Paseo's app can also word a notice about an agent itself. That was for daemons from before they
/// sent the words. The port's client can't follow the events of those, so here such a message is no
/// notice.
#[derive(Debug)]
pub struct Teller {
    host: String,
    /// The time of the last message for a notice about each agent, if it was one.
    told: HashMap<String, Option<Time>>,
}

impl Teller {
    /// `host` is the ID that the daemon gives itself.
    pub fn new(host: impl Into<String>) -> Self {
        Self {
            host: host.into(),
            told: HashMap::new(),
        }
    }

    pub fn agent(
        &mut self,
        said: &AgentSays,
        sight: Sight<'_>,
        wanted: &Notifications,
    ) -> Option<Notice> {
        let happening = match said.reason {
            AgentReason::Permission => Happening::AgentPermission,
            AgentReason::Error => Happening::AgentError,
            AgentReason::Finished => Happening::AgentFinished,
        };
        let is_seen = sight == Sight::App(Some(&said.agent_id));
        if !said.should_notify || is_seen || !wants(wanted, happening) {
            return None;
        }
        self.is_news(said).then_some(())?;
        let words = said.notification.as_ref()?;
        let workspace = words.data.workspace_id.as_deref();
        workspace.filter(|id| !id.is_empty())?;
        let carried = to_value(&words.data).unwrap_or_default();
        Some(Notice::new(&words.title, &words.body, &carried))
    }

    /// Whether it is later than the last one about this agent. A time that is none is always news.
    fn is_news(&mut self, said: &AgentSays) -> bool {
        let at = Time::parse(&said.timestamp);
        let last = self.told.get(&said.agent_id).copied().flatten();
        let is_news = last.is_none() || at.is_none() || at > last;
        if is_news {
            self.told.insert(said.agent_id.clone(), at);
        }
        is_news
    }

    pub fn terminal(&self, said: &TerminalSays, wanted: &Notifications) -> Option<Notice> {
        let happening = match said.reason {
            TerminalReason::NeedsInput => Happening::TerminalNeedsInput,
            TerminalReason::Finished => Happening::TerminalFinished,
        };
        if !said.should_notify || !wants(wanted, happening) {
            return None;
        }
        let carried = json!({
            "serverId": said.server_id.as_ref().unwrap_or(&self.host),
            "terminalId": said.terminal_id,
            "workspaceId": said.workspace_id,
        });
        Some(Notice::new(&said.title, &said.body, &carried))
    }

    pub fn plugin(&self, said: &PluginSays, wanted: &Notifications) -> Option<Notice> {
        let plugins = &wanted.plugins;
        let is_muted = plugins.muted().contains(&said.plugin_id);
        if !said.should_notify || !wanted.are_on || !plugins.are_on || is_muted {
            return None;
        }
        let carried = json!({
            "kind": "plugin",
            "serverId": said.server_id.as_ref().unwrap_or(&self.host),
            "pluginId": said.plugin_id,
            "notificationId": said.notification_id,
            "open": said.open,
            "data": said.data,
        });
        Some(Notice::new(&said.title, &said.body, &carried))
    }
}

const fn wants(wanted: &Notifications, happening: Happening) -> bool {
    wanted.are_on && wanted.tells(happening)
}
