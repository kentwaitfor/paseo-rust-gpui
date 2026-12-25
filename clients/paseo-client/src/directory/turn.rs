//! Whether an agent works right now, and on which turn.
//!
//! Two things tell: what the daemon says of the agent, and what happens in its chat. They come in
//! any order, so one that is late must not open a turn again that has ended.

use paseo_protocol::{AgentSnapshotPayload, AgentStatus};
use serde::{Deserialize, Serialize};

use crate::chat::Time;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Turn {
    /// Nothing runs. `ended` is the last turn, if it is known.
    Idle {
        ended: Option<String>,
    },
    /// The next turn starts by itself.
    Next {
        ended: Option<String>,
    },
    Open(OpenTurn),
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct OpenTurn {
    /// Daemons before 0.2.6 do not say it.
    pub id: Option<String>,
    pub started: Option<Time>,
}

/// What happens in the chat of an agent.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum TurnNews {
    Opened {
        turn: OpenTurn,
        /// The daemon sends the prompt before it says that the turn started.
        by_prompt: bool,
    },
    Closed {
        id: Option<String>,
        next_follows: bool,
    },
}

/// An attempt of the user to stop a turn.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StopId(pub(super) u64);

impl Default for Turn {
    fn default() -> Self {
        Self::Idle { ended: None }
    }
}

impl Turn {
    /// What the daemon says of the agent.
    pub(super) fn said(said: &AgentSnapshotPayload) -> Self {
        let time = |text: Option<&str>| text.and_then(Time::parse);
        match &said.active_turn {
            Some(Some(turn)) => Self::Open(OpenTurn {
                id: Some(turn.turn_id.clone()),
                started: time(turn.started_at.as_deref()),
            }),
            None if said.status == AgentStatus::Running => Self::Open(OpenTurn {
                id: None,
                started: time(said.last_user_message_at.as_deref()),
            }),
            _ if said.next_turn_pending == Some(true) => Self::Next { ended: None },
            _ => Self::default(),
        }
    }

    /// Follows what the daemon says of the agent now.
    pub(super) fn follow(self, said: Self) -> Self {
        match (self, said) {
            (own, Self::Open(turn)) => own.open(turn),
            (own @ Self::Next { .. }, Self::Next { .. }) => own,
            (Self::Idle { ended }, Self::Next { .. }) => Self::Next { ended },
            (Self::Open(_), Self::Next { .. }) => Self::Next { ended: None },
            (own @ Self::Idle { .. }, Self::Idle { .. }) => own,
            (_, Self::Idle { .. }) => Self::default(),
        }
    }

    pub(crate) fn hear(self, news: TurnNews) -> Self {
        match news {
            TurnNews::Opened {
                turn,
                by_prompt: true,
            } if self.is_other(turn.id.as_deref()) => self,
            TurnNews::Opened { turn, .. } => self.open(turn),
            TurnNews::Closed { id, .. } if self.is_other(id.as_deref()) => self,
            TurnNews::Closed { id, next_follows } => {
                let own = match self {
                    Self::Open(turn) => turn.id,
                    Self::Idle { ended } | Self::Next { ended } => ended,
                };
                let ended = id.or(own);
                if next_follows {
                    Self::Next { ended }
                } else {
                    Self::Idle { ended }
                }
            }
        }
    }

    /// Whether an attempt to stop this turn goes on when the daemon says this.
    pub(super) fn still_stops_after(&self, said: &Self) -> bool {
        match said {
            Self::Idle { .. } => false,
            Self::Next { .. } => true,
            Self::Open(turn) => !self.gives_way_to(turn),
        }
    }

    /// Whether an attempt to stop this turn goes on after this.
    pub(super) fn still_stops_with(&self, news: &TurnNews) -> bool {
        match news {
            TurnNews::Closed { id, .. } => self.is_other(id.as_deref()),
            TurnNews::Opened { turn, by_prompt } => {
                *by_prompt && self.is_other(turn.id.as_deref()) || !self.gives_way_to(turn)
            }
        }
    }

    fn gives_way_to(&self, turn: &OpenTurn) -> bool {
        matches!(self, Self::Open(own) if own.id != turn.id)
    }

    /// Whether a turn is open that surely is not this one.
    fn is_other(&self, id: Option<&str>) -> bool {
        let own = match self {
            Self::Open(turn) => turn.id.as_deref(),
            Self::Idle { .. } | Self::Next { .. } => None,
        };
        own.zip(id).is_some_and(|(own, id)| own != id)
    }

    fn open(self, turn: OpenTurn) -> Self {
        match &self {
            // It came late.
            Self::Idle { ended: Some(ended) } | Self::Next { ended: Some(ended) }
                if turn.id.as_ref() == Some(ended) =>
            {
                self
            }
            Self::Open(own) if own.id == turn.id => Self::Open(OpenTurn {
                started: own.started.or(turn.started),
                ..turn
            }),
            _ => Self::Open(turn),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn open(id: &str) -> OpenTurn {
        OpenTurn {
            id: Some(id.into()),
            started: None,
        }
    }

    fn closed(id: &str, next_follows: bool) -> TurnNews {
        TurnNews::Closed {
            id: Some(id.into()),
            next_follows,
        }
    }

    #[test]
    fn a_turn_that_ended_does_not_open_again() {
        let turn = Turn::Open(open("one")).hear(closed("one", false));
        assert_eq!(turn.clone().follow(Turn::Open(open("one"))), turn);
        assert_eq!(
            turn.follow(Turn::Open(open("two"))),
            Turn::Open(open("two"))
        );
    }

    #[test]
    fn the_end_of_another_turn_does_not_count() {
        let turn = Turn::Open(open("two"));
        assert_eq!(turn.clone().hear(closed("one", false)), turn);
    }

    #[test]
    fn a_prompt_opens_a_turn_only_if_no_other_one_runs() {
        let prompt = |id| TurnNews::Opened {
            turn: open(id),
            by_prompt: true,
        };
        assert_eq!(Turn::default().hear(prompt("one")), Turn::Open(open("one")));
        let running = Turn::Open(open("one"));
        assert_eq!(running.clone().hear(prompt("two")), running);
    }

    #[test]
    fn the_next_turn_waits_until_the_daemon_says_otherwise() {
        let next = Turn::Open(open("one")).hear(closed("one", true));
        assert_eq!(
            next,
            Turn::Next {
                ended: Some("one".into())
            }
        );
        assert_eq!(next.clone().follow(Turn::Next { ended: None }), next);
        assert_eq!(next.follow(Turn::default()), Turn::default());
    }

    #[test]
    fn stopping_goes_on_until_the_turn_ends_or_another_one_runs() {
        let opened = |id, by_prompt| TurnNews::Opened {
            turn: open(id),
            by_prompt,
        };
        let running = Turn::Open(open("one"));
        assert!(running.still_stops_after(&running));
        assert!(running.still_stops_after(&Turn::Next { ended: None }));
        assert!(!running.still_stops_after(&Turn::Open(open("two"))));
        assert!(!running.still_stops_after(&Turn::default()));
        assert!(running.still_stops_with(&closed("zero", false)));
        assert!(!running.still_stops_with(&closed("one", true)));
        assert!(running.still_stops_with(&opened("two", true)));
        assert!(!running.still_stops_with(&opened("two", false)));
        // A prompt that is on its way can be stopped before its turn opens.
        assert!(Turn::default().still_stops_with(&opened("one", false)));
    }
}
