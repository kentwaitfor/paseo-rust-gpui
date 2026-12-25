//! The settings of the daemon, kept up to date once somebody wants them.
//!
//! As in the original, they are asked for after each new connection, and the daemon tells of every
//! change in between. What was there stays to see without a connection.
//!
//! Lists in the settings, such as the profiles, are written as a whole. So changes wait for each
//! other, and each one starts from what the one before it left behind.

use std::collections::VecDeque;
use std::sync::Arc;

use paseo_protocol::{
    GetDaemonConfigRequestMessage, MutableDaemonConfig, MutableDaemonConfigPatch,
    SessionEventSubscription, SessionEventsSetSubscriptionRequest, SessionOutboundMessage,
    SetDaemonConfigRequestMessage,
};

use crate::connection::{Connection, Effect, QuestionId, State, SubscriptionId};
use crate::directory::Progress;
use crate::questions::Failure;
use crate::time::Moment;

/// The status under which the daemon tells of a change.
const CHANGED: &str = "daemon_config_changed";

/// Copies cost little.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Shown {
    /// [`Progress::Ready`] once the daemon named them, also after the connection is lost.
    pub progress: Progress,
    pub config: Option<Arc<MutableDaemonConfig>>,
}

/// Says what to write, once it is its turn. `None` if there is nothing to change any more.
pub type Change = Box<dyn FnOnce(&MutableDaemonConfig) -> Option<MutableDaemonConfigPatch> + Send>;

/// Changes nothing. Start from it to write one of the settings.
pub fn unchanged() -> MutableDaemonConfigPatch {
    MutableDaemonConfigPatch {
        relay: None,
        mcp: None,
        tools: None,
        usage: None,
        browser_tools: None,
        providers: None,
        remove_providers: None,
        metadata_generation: None,
        auto_archive_after_merge: None,
        enable_terminal_agent_hooks: None,
        idle_runtime_cleanup: None,
        resume_on_startup: None,
        resume_prompt: None,
        append_system_prompt: None,
        terminal_profiles: None,
        agent_profiles: None,
        plugins_enabled: None,
        plugins: None,
        features: None,
        extra: Default::default(),
    }
}

/// Told what came of a change. False if there was nothing to write, or no settings to change yet.
pub type Written = Box<dyn FnOnce(Result<bool, Failure>) + Send>;

/// Hand every effect of the connection to [`DaemonConfig::hear`].
#[derive(Default)]
pub struct DaemonConfig {
    shown: Shown,
    is_wanted: bool,
    /// `None` after the daemon refused it.
    news: Option<SubscriptionId>,
    question: Option<QuestionId>,
    waiting: VecDeque<(Change, Written)>,
    /// The change on its way.
    writing: Option<(QuestionId, Written)>,
    has_changed: bool,
}

impl DaemonConfig {
    pub fn shown(&self) -> &Shown {
        &self.shown
    }

    /// Whether anything is different since the last call.
    pub fn take_changed(&mut self) -> bool {
        std::mem::take(&mut self.has_changed)
    }

    /// Keeps the settings up to date from now on, over all connections to come. If that failed
    /// before, this tries it again.
    pub fn follow(&mut self, now: Moment, connection: &mut Connection) {
        self.is_wanted = true;
        if self.news.is_none() {
            let request = SessionEventsSetSubscriptionRequest {
                r#type: Default::default(),
                request_id: String::new(),
                events: vec![SessionEventSubscription::StatusDaemonConfigChanged],
                notifications: None,
            };
            self.news = Some(connection.subscribe(now, request));
            self.go_on(Progress::Loading);
        } else if matches!(self.shown.progress, Progress::Failed(_)) {
            self.ask(now, connection);
        }
    }

    /// Changes the settings after all changes before this one.
    pub fn change(
        &mut self,
        now: Moment,
        connection: &mut Connection,
        change: Change,
        written: Written,
    ) {
        self.waiting.push_back((change, written));
        self.write_next(now, connection);
    }

    fn write_next(&mut self, now: Moment, connection: &mut Connection) {
        while self.writing.is_none()
            && let Some((change, written)) = self.waiting.pop_front()
        {
            let config = self.shown.config.as_deref();
            let Some(patch) = config.and_then(change) else {
                written(Ok(false));
                continue;
            };
            let request = SetDaemonConfigRequestMessage {
                r#type: Default::default(),
                request_id: String::new(),
                config: patch,
            };
            self.writing = Some((connection.ask(now, request), written));
        }
    }

    /// Takes what is for the settings, and gives back everything else.
    pub fn hear(
        &mut self,
        now: Moment,
        connection: &mut Connection,
        effect: Effect,
    ) -> Option<Effect> {
        match effect {
            Effect::State(State::Connected) => {
                if self.is_wanted && self.news.is_none() {
                    self.follow(now, connection);
                }
                Some(effect)
            }
            // The daemon tells of every change from here on, so nothing is missed.
            Effect::Snapshot(id, _) if self.news == Some(id) => {
                self.ask(now, connection);
                None
            }
            Effect::Update(id, message) if self.news == Some(id) => {
                if let Some(config) = changed(&message) {
                    self.take(config);
                }
                None
            }
            Effect::Refused(id, failure) if self.news == Some(id) => {
                self.news = None;
                self.go_on(Progress::Failed(failure));
                None
            }
            Effect::Answer(id, answer) if self.question == Some(id) => {
                self.question = None;
                match answer {
                    Ok(message) => {
                        if let SessionOutboundMessage::GetDaemonConfigResponse(answer) = &*message {
                            self.take(answer.payload.config.clone());
                        }
                    }
                    Err(failure) => self.go_on(Progress::Failed(failure)),
                }
                None
            }
            Effect::Answer(id, answer) => {
                let Some((_, written)) = self.writing.take_if(|(own, _)| *own == id) else {
                    return Some(Effect::Answer(id, answer));
                };
                written(answer.map(|message| {
                    if let SessionOutboundMessage::SetDaemonConfigResponse(answer) = &*message {
                        self.take(answer.payload.config.clone());
                    }
                    true
                }));
                self.write_next(now, connection);
                None
            }
            other => Some(other),
        }
    }

    fn ask(&mut self, now: Moment, connection: &mut Connection) {
        let request = GetDaemonConfigRequestMessage {
            r#type: Default::default(),
            request_id: String::new(),
        };
        // An answer to an older question does not count any more.
        self.question = Some(connection.ask(now, request));
        self.go_on(Progress::Loading);
    }

    /// This says nothing once there are settings to see, because those stay.
    fn go_on(&mut self, progress: Progress) {
        if self.shown.config.is_none() && self.shown.progress != progress {
            self.shown.progress = progress;
            self.has_changed = true;
        }
    }

    fn take(&mut self, config: MutableDaemonConfig) {
        if self.shown.config.as_deref() != Some(&config) {
            self.shown = Shown {
                progress: Progress::Ready,
                config: Some(Arc::new(config)),
            };
            self.has_changed = true;
        }
    }
}

/// The new settings, if the message is about them and they can be read.
fn changed(message: &SessionOutboundMessage) -> Option<MutableDaemonConfig> {
    let SessionOutboundMessage::Status(told) = message else {
        return None;
    };
    let config = told.payload.extra.get("config")?;
    if told.payload.status != CHANGED {
        return None;
    }
    serde_json::from_value(config.clone()).ok()
}
