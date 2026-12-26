//! An agent as it is at one moment.

use std::ops::{Deref, DerefMut};
use std::sync::Arc;

use paseo_core::agents::Agent;

/// Everybody who reads an agent shares it, because there can be thousands and each is large. Whoever changes one gets
/// a copy first if others still read it, so what they have stays as it was.
#[derive(Debug, Clone, PartialEq)]
pub struct Snapshot(Arc<Agent>);

impl From<Agent> for Snapshot {
    fn from(agent: Agent) -> Self {
        Self(Arc::new(agent))
    }
}

impl From<Snapshot> for Agent {
    fn from(Snapshot(agent): Snapshot) -> Self {
        Arc::unwrap_or_clone(agent)
    }
}

impl Deref for Snapshot {
    type Target = Agent;

    fn deref(&self) -> &Agent {
        &self.0
    }
}

impl DerefMut for Snapshot {
    fn deref_mut(&mut self) -> &mut Agent {
        Arc::make_mut(&mut self.0)
    }
}
