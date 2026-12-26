//! Which workspaces were open last.

use serde_json::{Value, json};

use crate::key::{HostId, WorkspaceKey};

/// Under which name it is kept, in Paseo's shape.
pub const RECENT: &str = "paseo:workspace-mru";
const MOST: usize = 40;

/// The one that was opened last comes first.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Recent(Vec<WorkspaceKey>);

impl Recent {
    /// `None` if this is not what is kept. It can be deleted then.
    pub fn read(kept: &str) -> Option<Self> {
        let kept: Vec<Value> = serde_json::from_str(kept).ok()?;
        let mut own = Self::default();
        for key in kept.iter().map(read_key).collect::<Option<Vec<_>>>()? {
            if !own.0.contains(&key) {
                own.0.push(key);
            }
        }
        own.0.truncate(MOST);
        Some(own)
    }

    /// As it is kept.
    pub fn written(&self) -> String {
        let key = |key: &WorkspaceKey| json!({ "serverId": key.host.0, "workspaceId": key.id });
        Value::from_iter(self.0.iter().map(key)).to_string()
    }

    /// The user opened it. False if it was open already.
    pub fn visit(&mut self, key: &WorkspaceKey) -> bool {
        let Some(key) = trimmed(&key.host.0, &key.id) else {
            return false;
        };
        if self.0.first() == Some(&key) {
            return false;
        }
        self.0.retain(|other| *other != key);
        self.0.insert(0, key);
        self.0.truncate(MOST);
        true
    }

    pub fn iter(&self) -> impl Iterator<Item = &WorkspaceKey> {
        self.0.iter()
    }
}

fn read_key(kept: &Value) -> Option<WorkspaceKey> {
    let parts = kept.as_object().filter(|parts| parts.len() == 2)?;
    trimmed(
        parts.get("serverId")?.as_str()?,
        parts.get("workspaceId")?.as_str()?,
    )
}

/// `None` if a part is empty.
fn trimmed(host: &str, id: &str) -> Option<WorkspaceKey> {
    let (host, id) = (host.trim(), id.trim());
    (!host.is_empty() && !id.is_empty()).then(|| WorkspaceKey {
        host: HostId(host.into()),
        id: id.into(),
    })
}
