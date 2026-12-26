//! Takes over the projects and workspaces of another daemon.

use std::collections::{HashMap, HashSet};

use super::Workspaces;

/// What was new.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Taken {
    /// Their ids.
    pub projects: Vec<String>,
    pub workspaces: usize,
}

impl Workspaces {
    /// Adds what is not here yet, and changes nothing that is. A project at the folder of one that is in use here
    /// becomes that one.
    pub fn take(&mut self, others: Workspaces) -> Taken {
        let mut taken = Taken::default();
        let mut same = HashMap::new();
        for project in others.projects {
            if self.project(&project.project_id).is_some() {
                continue;
            }
            let here = self.projects.iter().find(|here| {
                here.archived_at.is_none()
                    && project.archived_at.is_none()
                    && here.root_path == project.root_path
            });
            if let Some(here) = here {
                same.insert(project.project_id, here.project_id.clone());
                continue;
            }
            taken.projects.push(project.project_id.clone());
            self.projects.push(project);
        }
        let known = self.workspaces.iter().map(|one| one.workspace_id.clone());
        let known: HashSet<_> = known.collect();
        for mut workspace in others.workspaces {
            if known.contains(&workspace.workspace_id) {
                continue;
            }
            let project = workspace.project_id.as_ref();
            if let Some(here) = project.and_then(|id| same.get(id)) {
                workspace.project_id = Some(here.clone());
            }
            taken.workspaces += 1;
            self.workspaces.push(workspace);
        }
        taken
    }
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::*;

    fn known(projects: &[(&str, &str, Option<&str>)], workspaces: &[(&str, &str)]) -> Workspaces {
        let projects = projects.iter().map(|(id, root, archived)| {
            json!({
                "projectId": id, "rootPath": root, "kind": "git", "displayName": id,
                "createdAt": "t", "updatedAt": "t", "archivedAt": archived,
            })
        });
        let workspaces = workspaces.iter().map(|(id, project)| {
            json!({
                "workspaceId": id, "projectId": project, "cwd": "/a", "kind": "directory",
                "displayName": id, "createdAt": "t", "updatedAt": "t", "archivedAt": null,
            })
        });
        Workspaces {
            projects: serde_json::from_value(projects.collect::<Value>()).unwrap(),
            workspaces: serde_json::from_value(workspaces.collect::<Value>()).unwrap(),
        }
    }

    #[test]
    fn takes_only_what_is_new_and_joins_projects_at_the_same_folder() {
        let mut here = known(
            &[("own", "/a", None), ("both", "/b", None)],
            &[("w1", "own")],
        );
        here.workspaces[0].title = Some("mine".into());
        let there = known(
            &[
                ("theirs", "/a", None),
                ("both", "/b", None),
                ("old", "/a", Some("t")),
                ("new", "/c", None),
            ],
            &[
                ("w1", "theirs"),
                ("w2", "theirs"),
                ("w3", "new"),
                ("w4", "old"),
            ],
        );
        let taken = here.take(there.clone());
        assert_eq!(taken.projects, ["old", "new"]);
        assert_eq!(taken.workspaces, 3);
        let places: Vec<_> = here
            .workspaces
            .iter()
            .map(|one| (&*one.workspace_id, one.project_id.as_deref().unwrap()))
            .collect();
        let want = [("w1", "own"), ("w2", "own"), ("w3", "new"), ("w4", "old")];
        assert_eq!(places, want);
        assert_eq!(here.workspaces[0].title.as_deref(), Some("mine"));
        let before = here.clone();
        assert_eq!(here.take(there), Taken::default());
        assert_eq!(here, before);
    }
}
