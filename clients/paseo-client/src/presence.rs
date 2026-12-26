//! Where the user is, for the daemon.
//!
//! It takes the mark from a terminal that the user looks at, and does not notify somebody who sits
//! in front of the agent anyway.

use std::time::Duration;

use jiff::{SignedDuration, Timestamp};
use paseo_protocol::{
    ClientHeartbeatMessage, ClientHeartbeatMessageDeviceType as Device, ClientHeartbeatMessageType,
    SessionInboundMessage, WSClientType,
};

use crate::connection::{Connection, Effect, State};
use crate::time::Moment;

/// From one report to the next while nothing changes.
const PAUSE: Duration = Duration::from_secs(15);
/// The least time between two reports only because the user does something.
const LEAST: Duration = Duration::from_secs(5);

/// What the user is with. It can be both, such as a terminal beside the chat of an agent.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Focus {
    pub agent: Option<String>,
    pub terminal: Option<String>,
}

/// Hand every effect of the connection to [`Presence::hear`].
#[derive(Debug)]
pub struct Presence {
    focus: Focus,
    /// When the user did something last, since 1970.
    active: Duration,
    is_visible: bool,
    /// Since 1970.
    visible_changed: Duration,
    /// The last report because the user did something, on the steady clock.
    hurried: Option<Duration>,
    /// The next report, on the steady clock. `None` without a connection.
    next: Option<Duration>,
}

impl Presence {
    /// Until somebody says otherwise, the user sees the app and is with nothing in it.
    pub fn new(now: Moment) -> Self {
        Self {
            focus: Focus::default(),
            active: now.wall,
            is_visible: true,
            visible_changed: now.wall,
            hurried: None,
            next: None,
        }
    }

    pub fn wake_at(&self) -> Option<Duration> {
        self.next
    }

    /// The regular report is due.
    pub fn tick(&mut self, now: Moment, connection: &mut Connection) {
        self.report(connection);
        self.next = Some(now.steady + PAUSE);
    }

    pub fn hear(&mut self, now: Moment, connection: &mut Connection, effect: Effect) -> Effect {
        match &effect {
            Effect::State(State::Connected) => self.tick(now, connection),
            Effect::State(_) => self.next = None,
            _ => {}
        }
        effect
    }

    pub fn set_focus(&mut self, now: Moment, connection: &mut Connection, focus: Focus) {
        if self.focus != focus {
            self.focus = focus;
            self.active = now.wall;
            self.report(connection);
        }
    }

    /// The user pressed, typed or scrolled, or came to the window.
    pub fn did_something(&mut self, now: Moment, connection: &mut Connection) {
        self.active = now.wall;
        let rests = self.hurried.is_some_and(|last| now.steady < last + LEAST);
        if !rests && connection.state() == &State::Connected {
            self.hurried = Some(now.steady);
            self.report(connection);
        }
    }

    /// Whether anything of the app is to see on the screen.
    pub fn set_visible(&mut self, now: Moment, connection: &mut Connection, is_visible: bool) {
        if self.is_visible == is_visible {
            return;
        }
        self.is_visible = is_visible;
        self.visible_changed = now.wall;
        if is_visible {
            self.active = now.wall;
        }
        self.report(connection);
    }

    /// How long nobody used the computer, whichever app they were in. It goes with the next report.
    pub fn set_idle(&mut self, now: Moment, idle: Duration) {
        self.active = self.active.max(now.wall.saturating_sub(idle));
    }

    fn report(&self, connection: &mut Connection) {
        if connection.state() != &State::Connected {
            return;
        }
        let device = match connection.settings().introduction.kind {
            WSClientType::Mobile => Device::Mobile,
            _ => Device::Web,
        };
        let Focus { agent, terminal } = self.focus.clone();
        let report = ClientHeartbeatMessage {
            r#type: ClientHeartbeatMessageType::ClientHeartbeat,
            device_type: device,
            focused_agent_id: agent,
            focused_terminal_id: Some(terminal),
            last_activity_at: written(self.active),
            app_visible: self.is_visible,
            app_visibility_changed_at: Some(written(self.visible_changed)),
        };
        // The next one tells the same, so nothing is lost with it.
        let _ = connection.tell(SessionInboundMessage::ClientHeartbeat(Box::new(report)));
    }
}

/// As JavaScript writes a time.
fn written(since_1970: Duration) -> String {
    let time = SignedDuration::try_from(since_1970)
        .ok()
        .and_then(|time| Timestamp::from_duration(time).ok());
    let time = time.unwrap_or(Timestamp::UNIX_EPOCH);
    format!("{time:.3}")
}
