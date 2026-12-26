//! Removing a project from the daemon, and what the user has to agree to before.

use paseo_client::directory::{Agent, Turn, Workspaces};
use paseo_protocol::WorkspaceArchiveWarning;

use crate::archiving::describe_loss;

/// What goes with a project.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Impact {
    pub workspaces: usize,
    pub agents: usize,
    /// Those of the agents that work right now.
    pub running: usize,
}

impl Impact {
    /// `project` is its id at the daemon that told of all this.
    pub fn of<'a>(
        project: &str,
        workspaces: &Workspaces,
        agents: impl Iterator<Item = &'a Agent>,
    ) -> Self {
        let own = active_workspaces(project, workspaces);
        let own: Vec<_> = own.map(|(id, _)| id.trim()).collect();
        let agents = agents.filter(|agent| {
            let workspace = agent.said.workspace_id.as_deref().map(str::trim);
            let is_archived = agent.said.archived_at.as_ref().is_some_and(Option::is_some);
            !is_archived && workspace.is_some_and(|id| own.contains(&id))
        });
        let mut impact = Self {
            workspaces: own.len(),
            ..Self::default()
        };
        for agent in agents {
            impact.agents += 1;
            impact.running += usize::from(!matches!(agent.turn, Turn::Idle { .. }));
        }
        impact
    }
}

/// The ids and names of what is in a project and not on its way out.
pub fn active_workspaces<'a>(
    project: &'a str,
    workspaces: &'a Workspaces,
) -> impl Iterator<Item = (&'a str, &'a str)> {
    let own = workspaces.iter().filter(move |own| {
        let is_archiving = own.archiving_at.as_ref().is_some_and(Option::is_some);
        !is_archiving && own.project_id.as_deref() == Some(project)
    });
    own.map(|own| (&*own.id, &*own.name))
}

/// What would be lost with a workspace of the project.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WorkspaceLoss {
    line: String,
}

impl WorkspaceLoss {
    /// `None` if there is nothing to warn of.
    pub fn new(workspace: &str, warnings: &[WorkspaceArchiveWarning]) -> Option<Self> {
        let reasons: Vec<_> = warnings.iter().map(describe_loss).collect();
        (!reasons.is_empty()).then(|| Self {
            line: format!("{workspace}: {}", reasons.join(", ")),
        })
    }
}

pub const REMOVE_TITLE: &str = "Remove project?";

/// The text of the question before a project is removed. `losses` is `None` if the daemon is too old
/// to tell of any. Such a daemon keeps the worktrees.
pub fn question_before_removing(
    name: &str,
    impact: Impact,
    losses: Option<&[WorkspaceLoss]>,
) -> String {
    let lines = losses.unwrap_or_default().iter().map(|own| &*own.line);
    let lines = lines.collect::<Vec<_>>().join("\n");
    let workspaces = several(impact.workspaces, "workspace");
    let agents = several(impact.agents, "agent");
    let text = match (losses, impact) {
        (
            _,
            Impact {
                workspaces: 0,
                agents: 0,
                ..
            },
        ) => {
            if !lines.is_empty() {
                return format!("Remove \"{name}\"?\n\n{lines}");
            }
            "remove the project from Paseo. Files on disk will not be changed.".into()
        }
        (Some(_), _) => {
            let what = match impact.agents {
                0 => workspaces,
                _ => format!("{workspaces} and {agents}"),
            };
            format!(
                "archive {what}, close terminals, and remove Paseo worktrees. Your project folder \
                 will not be changed."
            )
        }
        (None, Impact { agents: 0, .. }) => {
            format!("archive {workspaces} and close terminals. Files on disk will not be changed.")
        }
        (None, Impact { running: 0, .. }) => format!(
            "archive {workspaces} and {agents}, and close terminals. Files on disk will not be \
             changed."
        ),
        (None, _) => {
            let running = several(impact.running, "running agent");
            format!(
                "archive {workspaces} and stop {running} (archiving {agents} and closing \
                 terminals). Files on disk will not be changed."
            )
        }
    };
    let text = format!("Remove \"{name}\"?\n\nThis will {text}");
    match lines.is_empty() {
        true => text,
        false => format!("{text}\n\n{lines}"),
    }
}

fn several(many: usize, what: &str) -> String {
    format!("{many} {what}{}", if many == 1 { "" } else { "s" })
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    const fn impact(workspaces: usize, agents: usize, running: usize) -> Impact {
        Impact {
            workspaces,
            agents,
            running,
        }
    }

    fn asked(impact: Impact, losses: Option<&[WorkspaceLoss]>) -> String {
        let text = question_before_removing("one", impact, losses);
        let start = "Remove \"one\"?\n\n";
        text.strip_prefix(start).expect("the question").to_owned()
    }

    #[test]
    fn the_question_counts_what_goes_with_it() {
        let nothing = "This will remove the project from Paseo. Files on disk will not be changed.";
        assert_eq!(asked(impact(0, 0, 0), Some(&[])), nothing);
        assert_eq!(asked(impact(0, 0, 0), None), nothing);
        assert_eq!(
            asked(impact(1, 0, 0), Some(&[])),
            "This will archive 1 workspace, close terminals, and remove Paseo worktrees. Your \
             project folder will not be changed."
        );
        assert_eq!(
            asked(impact(2, 1, 1), Some(&[])),
            "This will archive 2 workspaces and 1 agent, close terminals, and remove Paseo \
             worktrees. Your project folder will not be changed."
        );
    }

    #[test]
    fn an_older_daemon_does_less() {
        let end = "Files on disk will not be changed.";
        assert_eq!(
            asked(impact(1, 0, 0), None),
            format!("This will archive 1 workspace and close terminals. {end}")
        );
        assert_eq!(
            asked(impact(1, 2, 0), None),
            format!("This will archive 1 workspace and 2 agents, and close terminals. {end}")
        );
        assert_eq!(
            asked(impact(1, 2, 1), None),
            format!(
                "This will archive 1 workspace and stop 1 running agent (archiving 2 agents and \
                 closing terminals). {end}"
            )
        );
    }

    #[test]
    fn what_would_be_lost_is_at_the_end() {
        let warnings = json!([{ "message": "a" }, { "message": "b" }]);
        let warnings: Vec<_> = serde_json::from_value(warnings).unwrap();
        assert_eq!(WorkspaceLoss::new("main", &[]), None);
        let losses = ["main", "tree"].map(|name| WorkspaceLoss::new(name, &warnings).unwrap());
        let text = asked(impact(2, 0, 0), Some(&losses));
        assert!(text.ends_with("will not be changed.\n\nmain: a, b\ntree: a, b"));
        assert_eq!(asked(impact(0, 0, 0), Some(&losses[..1])), "main: a, b");
    }
}
