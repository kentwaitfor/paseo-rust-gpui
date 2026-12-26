//! Lets daemons come and go while the page for a new workspace is open, which has to take the same
//! one as the original app.
//!
//! `clients/compare/record-new-workspace-hosts.mjs` made the stories.

use std::collections::BTreeSet;

use paseo_protocol::{CreationSnapshotWorkspace, WorkspaceProjectDescriptorPayload};
use paseo_workspaces::new_workspace::{HostChoice, Reach, Standing};
use paseo_workspaces::{Abilities, Activities, Catalog, Host, HostId, Told};
use serde::Deserialize;
use serde_json::json;

#[derive(Deserialize)]
struct Story {
    wanted: Option<String>,
    last: Option<Last>,
    steps: Vec<Step>,
}

/// The workspace that was open last.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Last {
    host: String,
    project_id: Option<String>,
    project_kind: String,
    project_root_path: String,
    project_key: Option<String>,
}

#[derive(Deserialize)]
struct Step {
    all: Vec<Daemon>,
    picked: Option<String>,
    chosen: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Daemon {
    server_id: String,
    status: String,
    adds_workspaces: bool,
    projects: Vec<WorkspaceProjectDescriptorPayload>,
}

impl Last {
    fn workspace(&self) -> CreationSnapshotWorkspace {
        let project = self.project_key.as_ref().map(|key| {
            let checkout = json!({
                "cwd": "/w", "isGit": false, "currentBranch": null, "remoteUrl": null,
                "worktreeRoot": null, "isPaseoOwnedWorktree": false, "mainRepoRoot": null,
            });
            json!({ "projectKey": key, "projectName": "", "checkout": checkout })
        });
        let mut said = json!({
            "id": "w", "projectId": self.project_id, "projectDisplayName": "",
            "projectRootPath": self.project_root_path, "workspaceDirectory": "/w",
            "projectKind": self.project_kind, "workspaceKind": "local_checkout", "name": "w",
            "status": "done", "activityAt": null,
        });
        if let Some(project) = project {
            said["project"] = project;
        }
        serde_json::from_value(said).unwrap()
    }
}

fn reach(status: &str) -> Reach {
    match status {
        "online" => Reach::Online,
        "idle" | "connecting" => Reach::Unknown,
        "offline" | "error" => Reach::Away,
        other => panic!("no status: {other}"),
    }
}

fn follow(choice: &mut HostChoice, all: &[Daemon], last: Option<&Last>) {
    let ids: Vec<_> = all
        .iter()
        .map(|own| HostId(own.server_id.clone()))
        .collect();
    let (activities, labels, none) = (Activities::default(), Catalog::default(), BTreeSet::new());
    let all = all.iter().zip(&ids).map(|(own, id)| {
        let host = Host {
            id,
            name: "",
            told: Some(Told {
                projects: own.projects.iter().collect(),
                workspaces: vec![],
            }),
            activities: &activities,
            is_connected: own.status == "online",
            has_times: true,
            adds_workspaces: own.adds_workspaces,
            adds_loose_workspaces: true,
            can: Abilities::default(),
            labels: &labels,
            archiving: &none,
            removing: &none,
        };
        let last = last.filter(|last| last.host == id.0).map(Last::workspace);
        Standing::of(&host, reach(&own.status), last.as_ref())
    });
    choice.follow(&all.collect::<Vec<_>>());
}

#[test]
fn the_same_daemon_is_taken_as_in_the_original() {
    let mut count = 0;
    for (story, line) in include_str!("original-new-workspace-hosts.jsonl")
        .lines()
        .enumerate()
    {
        let Story {
            wanted,
            last,
            steps,
        } = serde_json::from_str(line).unwrap();
        let mut choice = HostChoice::new(wanted.map(HostId));
        for (
            at,
            Step {
                all,
                picked,
                chosen,
            },
        ) in steps.into_iter().enumerate()
        {
            if let Some(picked) = picked {
                choice.pick(HostId(picked));
            }
            follow(&mut choice, &all, last.as_ref());
            let own = choice.chosen().map_or("", |host| &host.0);
            assert_eq!(own, chosen, "story {story}, step {at}");
        }
        count += 1;
    }
    assert_eq!(count, 80);
}
