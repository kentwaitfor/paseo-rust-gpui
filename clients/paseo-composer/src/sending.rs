//! When a message goes, and what the button beside it does.

use paseo_client::prompts::When;
use paseo_protocol::ActiveTurnBehavior;

/// What the user set for messages that are written while the agent works.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum SendBehavior {
    /// The agent stops its turn for it.
    Interrupt,
    /// The agent takes it into its turn.
    #[default]
    Steer,
    /// It waits for the end of the turn.
    Queue,
}

/// The key that sends a message.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum SendKey {
    #[default]
    Return,
    /// Return with Command or Control. Return alone makes a new line then.
    WithCommand,
}

/// All that decides what happens with a message.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Situation {
    pub behavior: SendBehavior,
    pub key: SendKey,
    pub is_working: bool,
    /// The agent waits for an answer of the user. A message behind that would never go.
    pub waits_for_permission: bool,
    /// The daemon can keep messages.
    pub has_queue: bool,
    /// The agent goes on with another provider from the message on. It only does so after its turn.
    pub switches: bool,
}

/// The button at the end of the box.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Button {
    /// It is there but there is nothing to send.
    Nothing,
    Send,
    /// A message is on its way. A press stops the agent, if it works.
    Sending,
    Stop,
}

impl Situation {
    /// What happens in this situation, which is not always what the user set.
    fn active(self) -> SendBehavior {
        match self.behavior {
            SendBehavior::Queue if self.waits_for_permission => SendBehavior::Interrupt,
            SendBehavior::Queue if !self.has_queue => SendBehavior::Steer,
            behavior => behavior,
        }
    }

    /// As in Paseo, this goes by the setting. Where a message can't wait, it interrupts, also if the
    /// button says that it steers.
    fn now(self) -> When {
        When::Now(match self.behavior {
            SendBehavior::Steer => ActiveTurnBehavior::Steer,
            SendBehavior::Interrupt | SendBehavior::Queue => ActiveTurnBehavior::Interrupt,
        })
    }

    fn waits(self) -> bool {
        let waits = self.switches || self.active() == SendBehavior::Queue;
        waits && self.is_working && self.has_queue
    }

    /// For Return. `None` if it makes a new line.
    pub fn press(self, has_command: bool) -> Option<When> {
        match self.key {
            SendKey::WithCommand => has_command.then(|| self.send()),
            SendKey::Return if has_command => Some(self.send_otherwise()),
            SendKey::Return => Some(self.send()),
        }
    }

    /// For a press on the button.
    pub fn send(self) -> When {
        if self.waits() {
            When::Later
        } else {
            self.now()
        }
    }

    /// For a long press on the button. While the agent works it is the other way round.
    pub fn send_otherwise(self) -> When {
        if self.is_working && self.has_queue && (self.switches || !self.waits()) {
            When::Later
        } else {
            self.now()
        }
    }

    pub fn button(self, has_text: bool, is_sending: bool) -> Button {
        match (has_text, self.is_working) {
            (true, _) if is_sending => Button::Sending,
            (true, _) => Button::Send,
            (false, true) => Button::Stop,
            (false, false) if is_sending => Button::Sending,
            (false, false) => Button::Nothing,
        }
    }

    /// What a screen reader says for [`Button::Send`].
    pub fn label(self) -> &'static str {
        match self.active() {
            _ if !self.is_working => "Send message",
            SendBehavior::Queue => "Queue message",
            SendBehavior::Steer => "Send and steer",
            SendBehavior::Interrupt => "Send and interrupt",
        }
    }

    /// What a screen reader adds to it if a long press does something else.
    pub fn hint(self) -> Option<&'static str> {
        let has_other = self.is_working && self.has_queue;
        has_other.then(|| match self.send_otherwise() {
            When::Later => "Long press to queue",
            When::Now(_) => "Long press to send now",
        })
    }

    /// The same in a few letters.
    pub fn short_label(self) -> &'static str {
        if self.is_working && self.active() == SendBehavior::Queue {
            "Queue"
        } else {
            "Send"
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const STEER: When = When::Now(ActiveTurnBehavior::Steer);
    const INTERRUPT: When = When::Now(ActiveTurnBehavior::Interrupt);

    fn working(behavior: SendBehavior) -> Situation {
        Situation {
            behavior,
            key: SendKey::default(),
            is_working: true,
            waits_for_permission: false,
            has_queue: true,
            switches: false,
        }
    }

    #[test]
    fn a_working_agent_gets_a_message_as_the_user_set_it() {
        const QUEUE: Option<&str> = Some("Long press to queue");
        const NOW: Option<&str> = Some("Long press to send now");
        for (behavior, send, otherwise, label, hint) in [
            (
                SendBehavior::Steer,
                STEER,
                When::Later,
                "Send and steer",
                QUEUE,
            ),
            (
                SendBehavior::Interrupt,
                INTERRUPT,
                When::Later,
                "Send and interrupt",
                QUEUE,
            ),
            (
                SendBehavior::Queue,
                When::Later,
                INTERRUPT,
                "Queue message",
                NOW,
            ),
        ] {
            let situation = working(behavior);
            assert_eq!(situation.send(), send);
            assert_eq!(situation.send_otherwise(), otherwise);
            assert_eq!(situation.label(), label);
            assert_eq!(situation.hint(), hint);
        }
    }

    #[test]
    fn an_idle_agent_gets_it_now() {
        for behavior in [SendBehavior::Steer, SendBehavior::Queue] {
            let idle = Situation {
                is_working: false,
                ..working(behavior)
            };
            assert_ne!(idle.send(), When::Later);
            assert_eq!(idle.send(), idle.send_otherwise());
            assert_eq!(idle.label(), "Send message");
            assert_eq!(idle.hint(), None);
        }
    }

    #[test]
    fn another_provider_always_waits_for_the_end_of_the_turn() {
        for behavior in [SendBehavior::Interrupt, SendBehavior::Queue] {
            let switches = Situation {
                switches: true,
                ..working(behavior)
            };
            assert_eq!(switches.send(), When::Later);
            assert_eq!(switches.send_otherwise(), When::Later);
        }
    }

    #[test]
    fn nothing_waits_behind_a_question_or_without_a_queue() {
        let asks = Situation {
            waits_for_permission: true,
            ..working(SendBehavior::Queue)
        };
        assert_eq!(asks.send(), INTERRUPT);
        assert_eq!(asks.label(), "Send and interrupt");
        let old = Situation {
            has_queue: false,
            ..working(SendBehavior::Queue)
        };
        assert_eq!(old.send(), INTERRUPT);
        assert_eq!(old.send_otherwise(), INTERRUPT);
        assert_eq!(old.label(), "Send and steer");
    }

    #[test]
    fn the_button_stops_an_agent_only_while_nothing_is_written() {
        let working = working(SendBehavior::Steer);
        let idle = Situation {
            is_working: false,
            ..working
        };
        assert_eq!(working.button(false, false), Button::Stop);
        assert_eq!(working.button(false, true), Button::Stop);
        assert_eq!(working.button(true, false), Button::Send);
        assert_eq!(idle.button(false, false), Button::Nothing);
        assert_eq!(idle.button(false, true), Button::Sending);
        assert_eq!(idle.button(true, true), Button::Sending);
    }

    #[test]
    fn return_alone_can_be_for_new_lines() {
        let mut situation = working(SendBehavior::Steer);
        assert_eq!(situation.press(false), Some(STEER));
        assert_eq!(situation.press(true), Some(When::Later));
        situation.key = SendKey::WithCommand;
        assert_eq!(situation.press(false), None);
        assert_eq!(situation.press(true), Some(STEER));
    }
}
