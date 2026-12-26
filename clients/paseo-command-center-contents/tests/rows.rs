//! Makes the rows of random hosts, which have to be those of the original.
//!
//! `clients/compare/record-command-center-rows.mjs` made them. Set `PASEO_ROWS` to another
//! recording for the test that is left out.

use std::collections::BTreeMap;
use std::rc::Rc;

use paseo_archive::{ArchivedAgent, Found, Place};
use paseo_client::chat::Time;
use paseo_client::directory::{Agent, OpenTurn, Placement, Shown, Turn, Workspaces};
use paseo_command_center::{Archived, Hit};
use paseo_command_center_contents::{Can, Host, Hosts, Link, Rows};
use paseo_command_center_entries::Paseo;
use paseo_protocol::{
    AgentSnapshotPayload, CreationSnapshotWorkspace, WorkspaceProjectDescriptorPayload,
};
use paseo_workspaces::{Activities, HostId, WorkspaceKey};
use paseo_workspaces_view::Picture;
use serde::Deserialize;
use serde_json::{Value, json};

#[derive(Deserialize)]
struct World {
    hosts: Vec<Told>,
    rows: Vec<Value>,
    archived: Vec<Value>,
    past: Vec<String>,
}

#[derive(Deserialize)]
struct Told {
    id: String,
    name: String,
    projects: Vec<WorkspaceProjectDescriptorPayload>,
    workspaces: Vec<CreationSnapshotWorkspace>,
    agents: Vec<Value>,
    archive: Vec<Put>,
    past: Vec<Inside>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Put {
    workspace_id: String,
    project_id: Option<String>,
    project_name: Option<String>,
    name: String,
    branch: Option<String>,
    archived_at: String,
    agents: Vec<Inside>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Inside {
    id: String,
    title: Option<String>,
    provider: String,
    archived_at: Option<String>,
}

fn time(text: &str) -> i64 {
    Time::parse(text).expect("a time").0
}

fn agent(base: &Value, own: &Value) -> Agent {
    let mut all = base.clone();
    let own = own.as_object().expect("an object").clone();
    all.as_object_mut().expect("an object").extend(own);
    let said: AgentSnapshotPayload = serde_json::from_value(all).expect("an agent");
    let turn = match said.active_turn {
        Some(Some(_)) => Turn::Open(OpenTurn::default()),
        _ => Turn::default(),
    };
    Agent {
        said,
        placement: Placement::Unsaid,
        turn,
        stopping: None,
    }
}

impl Told {
    fn host(&self, base: &Value) -> Host {
        let id = HostId(self.id.clone());
        let agents: Vec<_> = self.agents.iter().map(|own| agent(base, own)).collect();
        let mut activities = Activities::default();
        activities.follow(agents.iter(), &id);
        Host {
            id,
            name: self.name.clone(),
            link: Link::Connected,
            can: Can::NOTHING,
            directory: Shown {
                agents: agents.into_iter().collect(),
                workspaces: Workspaces::new(self.projects.clone(), self.workspaces.clone()),
                ..Shown::default()
            },
            activities: Rc::new(activities),
            latest_workspaces: None,
            latest_agents: BTreeMap::new(),
        }
    }

    fn place(&self, workspace: &str) -> Place<HostId> {
        Place {
            host: HostId(self.id.clone()),
            workspace: workspace.into(),
        }
    }
}

fn agent_of(agent: &paseo_command_center::Agent) -> Value {
    json!([agent.id, agent.title, agent.provider])
}

fn row(
    row: &paseo_command_center::Workspace<Paseo>,
    pictures: &BTreeMap<WorkspaceKey, Picture>,
) -> Value {
    let project = pictures[&row.key].project.as_ref();
    json!({
        "key": [row.key.host.0, row.key.id], "title": row.title, "subtitle": row.subtitle,
        "project": project.map(|(key, name)| [&key.0, &**name]), "number": row.change_request,
        "at": row.active_at, "background": row.background,
        "agents": row.agents.iter().map(|agent| agent_of(agent)).collect::<Vec<_>>(),
    })
}

fn archived(put: &Put, told: &Told, through: &Value) -> Found<HostId> {
    let agents = put.agents.iter().map(|agent| {
        Rc::new(paseo_archive::Agent {
            id: agent.id.clone(),
            title: agent.title.clone(),
            provider: agent.provider.clone(),
        })
    });
    let agents: Vec<_> = agents.collect();
    let through = agents.iter().find(|agent| agent.id == *through).cloned();
    Found::Workspace {
        workspace: Rc::new(paseo_archive::Workspace {
            place: told.place(&put.workspace_id),
            name: put.name.clone(),
            project: put.project_name.clone(),
            project_id: put.project_id.clone(),
            branch: put.branch.clone(),
            archived_at: time(&put.archived_at),
            agents,
        }),
        through,
    }
}

fn check(recording: &str) {
    let mut lines = recording.lines();
    let base = serde_json::from_str(lines.next().expect("an agent")).expect("JSON");
    for (number, line) in lines.enumerate() {
        let world: World = serde_json::from_str(line).expect("a world");
        let hosts = world.hosts.iter().map(|told| told.host(&base));
        let rows = Rows::of(&Hosts(hosts.collect()));
        let own = rows.workspaces.iter();
        let own: Vec<_> = own.map(|one| row(one, &rows.pictures)).collect();
        assert_eq!(own, world.rows, "world {number}");

        let mut expected = world.archived.iter();
        let mut titles = world.past.iter();
        for told in &world.hosts {
            for put in &told.archive {
                let expected = expected.next().expect("a row for each");
                let mut pictures = BTreeMap::new();
                let found = archived(put, told, &expected["through"]);
                let Archived::Workspace(Hit { workspace, through }) =
                    rows.found(&found, &mut pictures)
                else {
                    panic!("a workspace stays one")
                };
                let mut own = row(&workspace, &pictures);
                own["through"] = expected["through"].clone();
                own["shows"] = through.map_or(Value::Null, |agent| agent_of(&agent));
                assert_eq!(own, *expected, "world {number}");
            }
            for past in &told.past {
                let agent = Found::Agent(Rc::new(ArchivedAgent {
                    place: told.place("w0"),
                    id: past.id.clone(),
                    title: past.title.clone(),
                    provider: past.provider.clone(),
                    archived_at: time(past.archived_at.as_deref().expect("a time")),
                }));
                let Archived::Agent(own) = rows.found(&agent, &mut BTreeMap::new()) else {
                    panic!("an agent stays one")
                };
                assert_eq!(Some(&own.title), titles.next(), "world {number}");
            }
        }
    }
}

#[test]
fn the_rows_are_those_of_the_original() {
    check(include_str!("original-rows.jsonl"));
}

#[test]
#[ignore = "needs another recording"]
fn the_rows_are_those_of_another_recording() {
    let file = std::env::var("PASEO_ROWS").expect("the file");
    check(&std::fs::read_to_string(file).expect("a recording"));
}
