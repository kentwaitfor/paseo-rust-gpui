//! The labels that a daemon has for its workspaces, each with its color.
//!
//! The daemon numbers every change to them. A workspace has only the names of its labels.

use crate::chat::text::is_space;
use paseo_protocol::{
    WorkspaceLabelAssignmentSetRequest, WorkspaceLabelColor, WorkspaceLabelDefinition,
    WorkspaceLabelDeleteInspectRequest, WorkspaceLabelDeleteRequest, WorkspaceLabelListRequest,
    WorkspaceLabelListRequestSubscribe, WorkspaceLabelListRequestSync,
    WorkspaceLabelListResponsePayload, WorkspaceLabelListResponsePayloadSyncMode as Mode,
    WorkspaceLabelUpdatePayload, WorkspaceLabelUpdateRequest,
};

/// What is the same for all ways to write one name: "Needs  review" and "needs review".
pub fn key(name: &str) -> String {
    normalized(name).to_lowercase()
}

/// A name as daemons keep it.
pub fn normalized(name: &str) -> String {
    let words: Vec<_> = name
        .split(is_space)
        .filter(|word| !word.is_empty())
        .collect();
    words.join(" ")
}

/// Asks for all labels, and for every change from then on.
pub fn follow() -> WorkspaceLabelListRequest {
    WorkspaceLabelListRequest {
        subscribe: Some(WorkspaceLabelListRequestSubscribe {
            subscription_id: None,
        }),
        ..question(None)
    }
}

const fn question(sync: Option<WorkspaceLabelListRequestSync>) -> WorkspaceLabelListRequest {
    WorkspaceLabelListRequest {
        r#type: paseo_protocol::WorkspaceLabelListRequestType::WorkspaceLabelListRequest,
        request_id: String::new(),
        subscribe: None,
        sync,
    }
}

/// Gives a workspace a label, or takes it away. The daemon makes the label if it has none of that
/// name.
pub fn assign(
    workspace: &str,
    label: WorkspaceLabelDefinition,
    is_assigned: bool,
) -> WorkspaceLabelAssignmentSetRequest {
    WorkspaceLabelAssignmentSetRequest {
        r#type: Default::default(),
        request_id: String::new(),
        workspace_id: workspace.into(),
        label,
        assigned: is_assigned,
    }
}

/// Gives a label another name or another color, for all workspaces that have it.
pub fn update(
    name: &str,
    new_name: Option<String>,
    color: Option<WorkspaceLabelColor>,
) -> WorkspaceLabelUpdateRequest {
    WorkspaceLabelUpdateRequest {
        r#type: Default::default(),
        request_id: String::new(),
        name: name.into(),
        new_name,
        color,
    }
}

/// Takes a label from all workspaces, and forgets it.
pub fn delete(name: &str) -> WorkspaceLabelDeleteRequest {
    WorkspaceLabelDeleteRequest {
        r#type: Default::default(),
        request_id: String::new(),
        name: name.into(),
    }
}

/// Asks how many workspaces have a label, and changes nothing.
pub fn inspect_delete(name: &str) -> WorkspaceLabelDeleteInspectRequest {
    WorkspaceLabelDeleteInspectRequest {
        r#type: Default::default(),
        request_id: String::new(),
        name: name.into(),
    }
}

/// The labels as far as the daemon has told of them.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Labels {
    all: Vec<WorkspaceLabelDefinition>,
    /// The last change that is in them.
    last: Option<WorkspaceLabelListRequestSync>,
}

impl Labels {
    /// The oldest first.
    pub fn all(&self) -> &[WorkspaceLabelDefinition] {
        &self.all
    }

    /// Asks for what came after the last change.
    pub fn question(&self) -> WorkspaceLabelListRequest {
        question(self.last.clone())
    }

    pub fn take(&mut self, said: &WorkspaceLabelListResponsePayload) {
        if said.sync.mode == Mode::Snapshot {
            self.all.clear();
        }
        for gone in &said.sync.removals {
            self.remove(&gone.name);
        }
        for label in &said.labels {
            self.put(label);
        }
        self.last = Some(WorkspaceLabelListRequestSync {
            generation: said.sync.generation.clone(),
            after_seq: said.sync.head_seq,
        });
    }

    /// False if a change before this one is missing. Ask for all that is missing then.
    #[must_use]
    pub fn hear(&mut self, said: &WorkspaceLabelUpdatePayload) -> bool {
        let (generation, seq) = match said {
            WorkspaceLabelUpdatePayload::Upsert(said) => (&said.generation, said.seq),
            WorkspaceLabelUpdatePayload::Remove(said) => (&said.generation, said.seq),
        };
        let Some(last) = &mut self.last else {
            return false;
        };
        if last.generation != *generation || last.after_seq + 1 != seq {
            return false;
        }
        last.after_seq = seq;
        match said {
            WorkspaceLabelUpdatePayload::Upsert(said) => {
                if let Some(before) = said.previous_name.as_ref().filter(|own| !own.is_empty()) {
                    self.remove(before);
                }
                self.put(&said.label);
            }
            WorkspaceLabelUpdatePayload::Remove(said) => self.remove(&said.name),
        }
        true
    }

    fn remove(&mut self, name: &str) {
        let gone = key(name);
        self.all.retain(|own| key(&own.name) != gone);
    }

    /// One that is there already keeps its place.
    fn put(&mut self, label: &WorkspaceLabelDefinition) {
        let new = key(&label.name);
        match self.all.iter_mut().find(|own| key(&own.name) == new) {
            Some(own) => *own = label.clone(),
            None => self.all.push(label.clone()),
        }
    }
}
