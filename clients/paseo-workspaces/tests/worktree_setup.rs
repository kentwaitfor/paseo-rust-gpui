//! Follows random setups of worktrees, which has to look as in the original app.
//!
//! `clients/compare/record-worktree-setup.mjs` made them. `PASEO_WORKTREE_SETUPS` names another recording.

use std::{env, fs};

use paseo_protocol::WorkspaceSetupSnapshot;
use paseo_workspaces::worktree_setup::{
    Command, CommandState, Opened, Shown, Status, WorktreeSetup,
};
use serde::Deserialize;
use serde_json::{Value, json};

#[derive(Deserialize)]
struct Story {
    seed: u64,
    steps: Vec<Step>,
}

#[derive(Deserialize)]
struct Step {
    said: Option<WorkspaceSetupSnapshot>,
    pressed: Option<usize>,
    shown: Value,
}

fn row(setup: &WorktreeSetup, command: &Command, opened: &Opened) -> Value {
    let is_open = opened.has(setup, command);
    let output = command.output.as_deref().unwrap_or("No output");
    json!({
        "command": command.text,
        "duration": command.duration,
        "state": match command.state {
            CommandState::Running => "running",
            CommandState::Completed => "completed",
            CommandState::Failed => "failed",
        },
        "log": is_open.then_some(output),
        "problem": setup.problem_of(command).filter(|_| is_open),
    })
}

fn shown(said: Option<&WorktreeSetup>, opened: &Opened) -> Value {
    let status = said.map(|setup| setup.status);
    let icon = match status {
        Some(Status::Completed) => "completed",
        Some(Status::Failed | Status::Blocked) => "failed",
        Some(Status::Running) | None => "terminal",
    };
    let (mut alerts, mut rows, mut others) = (vec![], vec![], vec![]);
    match WorktreeSetup::shown(said) {
        Shown::Waiting => others.push("Setting up workspace..."),
        Shown::Nothing => others.push("No setup commands ran for this workspace."),
        Shown::Blocked(repository) => alerts.push(json!([
            "Setup was not run",
            format!(
                "This PR comes from {repository}, a different repository. Its setup and scripts could run code you have \
                 not reviewed."
            ),
        ])),
        Shown::Commands(setup) => {
            let commands = setup.commands.iter();
            rows = commands.map(|one| row(setup, one, opened)).collect();
            others.extend(setup.own_problem());
        }
    }
    json!({
        "status": Status::label(status), "tab": [Status::title(status), icon], "alerts": alerts, "rows": rows,
        "others": others,
    })
}

#[test]
fn setups_look_as_in_the_original() {
    let kept = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/original-worktree-setups.jsonl"
    );
    let file = env::var("PASEO_WORKTREE_SETUPS").unwrap_or_else(|_| kept.into());
    let stories = fs::read_to_string(file).expect("the recording");
    assert!(!stories.is_empty());
    for line in stories.lines() {
        let story: Story = serde_json::from_str(line).expect("a story");
        let (mut said, mut opened) = (None::<WorktreeSetup>, Opened::default());
        for (at, step) in story.steps.iter().enumerate() {
            match (step.pressed, &said) {
                (Some(row), Some(setup)) => opened.toggle(setup, &setup.commands[row]),
                _ => said = step.said.as_ref().map(WorktreeSetup::from),
            }
            let ours = shown(said.as_ref(), &opened);
            assert_eq!(ours, step.shown, "step {at} of story {}", story.seed);
        }
    }
}
