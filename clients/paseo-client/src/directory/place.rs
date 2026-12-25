//! How far the client is in the changes of the directory.

use paseo_protocol::{
    AgentUpdateMessagePayload, ProjectListResponseMessagePayloadSync, ProjectUpdateMessagePayload,
    WorkspaceUpdateMessagePayload,
};
use serde::{Deserialize, Serialize};

/// Numbers only compare within a generation, because the daemon starts over when it has to.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Place {
    pub generation: String,
    pub seq: i64,
}

/// Goes on to a place, but never back within a generation.
pub fn advance(place: &mut Option<Place>, to: Option<Place>) {
    let Some(to) = to else { return };
    let is_known = place
        .as_ref()
        .is_some_and(|place| place.generation == to.generation && place.seq >= to.seq);
    if !is_known {
        *place = Some(to);
    }
}

impl Place {
    fn new(generation: Option<&String>, seq: Option<i64>) -> Option<Self> {
        Some(Self {
            generation: generation.filter(|name| !name.is_empty())?.clone(),
            seq: seq?,
        })
    }

    pub fn of_answer(sync: &ProjectListResponseMessagePayloadSync) -> Self {
        Self {
            generation: sync.generation.clone(),
            seq: sync.head_seq,
        }
    }

    pub fn of_agent(update: &AgentUpdateMessagePayload) -> Option<Self> {
        match update {
            AgentUpdateMessagePayload::Upsert(one) => Self::new(one.generation.as_ref(), one.seq),
            AgentUpdateMessagePayload::Remove(one) => Self::new(one.generation.as_ref(), one.seq),
        }
    }

    pub fn of_workspace(update: &WorkspaceUpdateMessagePayload) -> Option<Self> {
        match update {
            WorkspaceUpdateMessagePayload::Upsert(one) => {
                Self::new(one.generation.as_ref(), one.seq)
            }
            WorkspaceUpdateMessagePayload::Remove(one) => {
                Self::new(one.generation.as_ref(), one.seq)
            }
        }
    }

    pub fn of_project(update: &ProjectUpdateMessagePayload) -> Option<Self> {
        match update {
            ProjectUpdateMessagePayload::Upsert(one) => Self::new(one.generation.as_ref(), one.seq),
            ProjectUpdateMessagePayload::Remove(one) => Self::new(one.generation.as_ref(), one.seq),
        }
    }
}
