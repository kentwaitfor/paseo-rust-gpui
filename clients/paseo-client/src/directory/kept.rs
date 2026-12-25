//! An agent as it is kept on the disk.

use paseo_protocol::{AgentSnapshotPayload, ProjectPlacementPayload};
use serde::{Deserialize, Serialize};

use super::agents::{Agent, Placement};
use super::turn::{OpenTurn, Turn};

/// Leaves out what is large or soon wrong, such as what the agent waits for.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct KeptAgent {
    pub said: AgentSnapshotPayload,
    placement: KeptPlacement,
    turn: Option<OpenTurn>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
enum KeptPlacement {
    Project(Box<ProjectPlacementPayload>),
    Nowhere,
    Unsaid,
}

impl KeptAgent {
    #[must_use]
    pub fn of(agent: &Agent) -> Self {
        let said = AgentSnapshotPayload {
            features: None,
            options: None,
            controls: None,
            effective_thinking_option_id: None,
            local_waiting_on: None,
            next_turn_pending: None,
            available_modes: vec![],
            pending_permissions: vec![],
            persistence: Some(None),
            runtime_info: None,
            usage_scope_key: None,
            last_usage: None,
            session_metrics: None,
            provider_unavailable: None,
            internal: None,
            ..agent.said.clone()
        };
        Self {
            said,
            placement: match &agent.placement {
                Placement::Project(project) => KeptPlacement::Project(project.clone()),
                Placement::Nowhere => KeptPlacement::Nowhere,
                Placement::Unsaid => KeptPlacement::Unsaid,
            },
            turn: match &agent.turn {
                Turn::Open(turn) => Some(turn.clone()),
                Turn::Idle { .. } | Turn::Next { .. } => None,
            },
        }
    }

    pub(super) fn into_agent(self) -> Agent {
        Agent {
            said: self.said,
            placement: match self.placement {
                KeptPlacement::Project(project) => Placement::Project(project),
                KeptPlacement::Nowhere => Placement::Nowhere,
                KeptPlacement::Unsaid => Placement::Unsaid,
            },
            turn: self.turn.map_or_else(Turn::default, Turn::Open),
            stopping: None,
        }
    }
}
