//! Where something is that is not in the open workspace.

use paseo_protocol::CreationSnapshotWorkspace;

use crate::change::ChangeRequest;
use crate::workspace::{branch, change, project_name};

/// What the row of a subagent says of its workspace.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Elsewhere {
    /// Only what the open workspace does not say already.
    pub place: Option<String>,
    pub change: Option<ChangeRequest>,
    /// How many lines were added and deleted, if any were.
    pub lines: Option<(u64, u64)>,
}

impl Elsewhere {
    /// `here` is the open workspace.
    pub fn new(
        there: &CreationSnapshotWorkspace,
        here: Option<&CreationSnapshotWorkspace>,
    ) -> Self {
        let ours = here.and_then(|here| here.project_id.as_deref());
        let theirs = there.project_id.as_deref();
        // Two without a project have nothing in common.
        let is_another = theirs.is_none() || theirs != ours;
        let place = if is_another {
            Some(project_name(there).unwrap_or_else(|| there.name.clone()))
        } else {
            // Without a branch, its name is all that there is to say.
            branch(there).is_none().then(|| there.name.clone())
        };
        Self {
            place,
            change: change(there),
            lines: changed_lines(there),
        }
    }

    /// There is nothing to say.
    pub fn is_empty(&self) -> bool {
        *self == Self::default()
    }
}

/// How many lines were added and deleted in a workspace, if any were.
pub fn changed_lines(workspace: &CreationSnapshotWorkspace) -> Option<(u64, u64)> {
    let lines = workspace.diff_stat.as_ref().and_then(Option::as_ref)?;
    let lines = (lines.additions.0 as u64, lines.deletions.0 as u64);
    Some(lines).filter(|lines| *lines != (0, 0))
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::*;

    fn workspace(project: Value, branch: Value, diff: Value) -> CreationSnapshotWorkspace {
        let said = json!({
            "id": "w", "name": "own", "status": "done", "workspaceKind": "worktree",
            "projectKind": "git", "projectId": project, "projectDisplayName": null, "projectRootPath": "/",
            "activityAt": null, "branch": branch, "diffStat": diff,
        });
        serde_json::from_value(said).unwrap()
    }

    #[test]
    fn it_only_says_what_is_news() {
        let here = workspace("/a".into(), "main".into(), Value::Null);
        let of = |there: &CreationSnapshotWorkspace| Elsewhere::new(there, Some(&here));
        let nothing = json!({ "additions": 0, "deletions": 0 });
        let beside = of(&workspace("/a".into(), "topic".into(), nothing));
        assert!(beside.is_empty());
        let folder = of(&workspace("/a".into(), Value::Null, Value::Null));
        assert_eq!(folder.place.as_deref(), Some("own"));
        let diff = json!({ "additions": 3, "deletions": 0 });
        let other = of(&workspace("/work/b".into(), "main".into(), diff));
        assert_eq!(other.place.as_deref(), Some("b"));
        assert_eq!(other.lines, Some((3, 0)));
        let loose = workspace(Value::Null, Value::Null, Value::Null);
        let loose = Elsewhere::new(&loose, Some(&loose));
        assert_eq!(loose.place.as_deref(), Some("own"));
    }
}
