//! The workspace that was open last, in Paseo's name and shape.

use paseo_ui::storage::Storage;
use paseo_workspaces::{HostId, WorkspaceKey};
use serde_json::{Value, json};

const NAME: &str = "paseo:last-workspace-route-selection";

pub(crate) fn read(storage: &dyn Storage) -> Option<WorkspaceKey> {
    let kept: Value = serde_json::from_str(&storage.read(NAME)?).ok()?;
    let text = |name: &str| {
        let text = kept[name].as_str()?.trim();
        (!text.is_empty()).then(|| text.to_owned())
    };
    Some(WorkspaceKey {
        host: HostId(text("serverId")?),
        id: text("workspaceId")?,
    })
}

/// The host of the workspace that was open last.
pub fn last_host(storage: &dyn Storage) -> Option<String> {
    read(storage).map(|key| key.host.0)
}

pub(crate) fn write(storage: &dyn Storage, key: &WorkspaceKey) {
    let kept = json!({ "serverId": key.host.0, "workspaceId": key.id });
    storage.write(NAME, &kept.to_string());
}

#[cfg(test)]
mod tests {
    use paseo_ui::storage::Memory;

    use super::*;

    #[test]
    fn it_reads_what_it_wrote_and_nothing_else() {
        let storage = Memory::default();
        assert_eq!(read(&storage), None);
        let key = WorkspaceKey {
            host: HostId("host".into()),
            id: "workspace".into(),
        };
        write(&storage, &key);
        assert_eq!(read(&storage), Some(key));
        for text in [
            "",
            "7",
            r#"{"serverId":"host"}"#,
            r#"{"serverId":" ","workspaceId":"w"}"#,
        ] {
            storage.write(NAME, text);
            assert_eq!(read(&storage), None, "{text}");
        }
    }
}
