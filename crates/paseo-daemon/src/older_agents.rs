//! Gives agents from before every agent had a workspace the one that they belong to.

use paseo_core::workspaces::Resident;

use crate::agents::{AgentError, Agents};
use crate::workspaces::{Directory, OpenError};

#[derive(Debug, thiserror::Error)]
pub enum PlacingError {
    #[error(transparent)]
    Workspaces(#[from] OpenError),
    #[error(transparent)]
    Agents(#[from] AgentError),
}

pub async fn place(agents: &Agents, workspaces: &Directory) -> Result<(), PlacingError> {
    let agents_here = agents.also_internal().await;
    let residents: Vec<_> = agents_here
        .iter()
        .map(|agent| Resident {
            cwd: workspaces.absolute(&agent.cwd),
            workspace: agent.workspace_id.clone(),
            archived: agent.archived_at.is_some(),
            created_at: agent.created_at.clone(),
            updated_at: agent.updated_at.clone(),
        })
        .collect();
    workspaces.make_first(&residents).await?;
    let mut placed = 0;
    for (agent, resident) in agents_here.iter().zip(&residents) {
        if resident.workspace.is_none()
            && let Some(workspace) = workspaces.owner(resident).await
        {
            agents.move_in(&agent.id, workspace).await?;
            placed += 1;
        }
    }
    if placed > 0 {
        tracing::info!(placed, "agents of an older version have a workspace now");
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::path::Path;
    use std::sync::Arc;

    use serde_json::json;

    use super::*;
    use crate::adapters::files::TestFolder;
    use crate::adapters::storage::Storage;
    use crate::catalogs::{Catalogs, Known, Providers};
    use crate::updates::Updates;

    async fn start(home: &Path) -> (Agents, Directory) {
        let updates = Arc::new(Updates::default());
        let user_home = home.join("user");
        let workspaces = Directory::load(home, "srv".into(), user_home, Arc::clone(&updates));
        let storage = Storage::open(home).unwrap();
        let known = Known::new(Providers::new());
        let catalogs = Arc::new(Catalogs::new(known, String::new(), Arc::clone(&updates)));
        let agents = Agents::load(catalogs, storage, updates).await;
        let (agents, workspaces) = (agents.unwrap(), workspaces.unwrap());
        place(&agents, &workspaces).await.unwrap();
        (agents, workspaces)
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn agents_of_an_older_version_get_workspaces_once() {
        let home = TestFolder::new();
        std::fs::create_dir_all(home.0.join("agents")).unwrap();
        std::fs::create_dir_all(home.0.join("work")).unwrap();
        std::fs::create_dir_all(home.0.join("workspaces/wks_1")).unwrap();
        let folder = |name: &str| home.0.join(name).to_string_lossy().into_owned();
        for (id, cwd, archived) in [
            ("new", folder("work"), None),
            (
                "old",
                folder("work/below"),
                Some("2026-02-02T00:00:00.000Z"),
            ),
            ("gone", folder("gone"), None),
            ("own", folder("workspaces/wks_1"), None),
        ] {
            let record = json!({
                "id": id, "provider": "p", "cwd": cwd, "archivedAt": archived,
                "createdAt": "2026-01-01T00:00:00.000Z", "updatedAt": "2026-02-01T00:00:00.000Z",
            });
            let path = home.0.join(format!("agents/{id}.json"));
            std::fs::write(path, record.to_string()).unwrap();
        }
        let mut seen = vec![];
        for _ in 0..2 {
            let (agents, workspaces) = start(&home.0).await;
            let all = workspaces.all().await;
            assert_eq!(all.len(), 1);
            let mut found = vec![];
            for id in ["new", "old", "gone", "own"] {
                let agent = agents.get(id).await.unwrap();
                assert_eq!(agent.updated_at, "2026-02-01T00:00:00.000Z");
                found.push(agent.workspace_id);
            }
            let id = all.into_iter().next();
            assert_eq!(found, [id.clone(), id, None, None]);
            agents.close().await;
            seen.push(found);
        }
        assert_eq!(seen[0], seen[1]);
    }
}
