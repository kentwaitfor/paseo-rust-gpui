//! Goes from one daemon to another on the page for a new workspace, which has to take the same
//! project there as the original app.
//!
//! `clients/compare/record-new-workspaces.mjs` made the stories, with `--several-hosts`.

use std::collections::BTreeSet;

use paseo_protocol::WorkspaceProjectDescriptorPayload;
use paseo_workspaces::new_workspace::{
    Candidate, Candidates, Choice, Choosing, Offer, Usual, Wish,
};
use paseo_workspaces::{Abilities, Activities, Catalog, Host, HostId, Told};
use serde::Deserialize;

#[derive(Deserialize)]
struct Story {
    start: Start,
    steps: Vec<Step>,
}

#[derive(Deserialize)]
struct Start {
    hosts: Vec<Daemon>,
    host: String,
    last: Option<Last>,
    route: Option<Route>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Daemon {
    id: String,
    adds_workspaces: bool,
    projects: Vec<WorkspaceProjectDescriptorPayload>,
}

/// The project of the workspace that was open last.
#[derive(Deserialize)]
struct Last {
    host: String,
    id: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Route {
    host: String,
    project_id: String,
    source_directory: String,
    display_name: String,
}

#[derive(Deserialize)]
struct Step {
    hosts: Option<Vec<Daemon>>,
    host: Option<String>,
    project: Option<String>,
    sees: Sees,
}

#[derive(Debug, PartialEq, Deserialize)]
struct Sees {
    choice: String,
    id: Option<String>,
    folder: Option<String>,
    projects: Vec<(String, String)>,
}

fn option_id(project: &Candidate) -> String {
    format!("project:{}", project.key.0)
}

struct Page {
    now: Start,
    choosing: Choosing,
}

impl Page {
    fn new(now: Start) -> Self {
        let project = now.route.as_ref().map(|route| {
            let (id, name) = (&route.project_id, &route.display_name);
            Candidate::untold(&route.host, id, name, &route.source_directory)
        });
        let no_project = false;
        let mut page = Self {
            now,
            choosing: Choosing::new(Wish {
                project,
                no_project,
            }),
        };
        page.settle();
        page
    }

    fn candidates(&self, chosen: &str) -> Candidates {
        let all = &self.now.hosts;
        let ids: Vec<_> = all.iter().map(|own| HostId(own.id.clone())).collect();
        let (activities, labels) = (Activities::default(), Catalog::default());
        let none = BTreeSet::new();
        let hosts = all.iter().zip(&ids).map(|(own, id)| Host {
            id,
            name: "",
            told: Some(Told {
                projects: own.projects.iter().collect(),
                workspaces: vec![],
            }),
            activities: &activities,
            is_connected: true,
            has_times: true,
            adds_workspaces: own.adds_workspaces,
            adds_loose_workspaces: true,
            can: Abilities::default(),
            labels: &labels,
            archiving: &none,
            removing: &none,
        });
        Candidates::among(&hosts.collect::<Vec<_>>(), &HostId(chosen.into()))
    }

    fn settle(&mut self) {
        let all = self.candidates(&self.now.host);
        let told = |host: &str, id: &str| {
            let Candidates { all, others } = self.candidates(host);
            all.into_iter().chain(others).find(|own| own.id == id)
        };
        let Start { last, route, .. } = &self.now;
        let last = last.as_ref().and_then(|last| told(&last.host, &last.id));
        let wanted = route
            .as_ref()
            .and_then(|own| told(&own.host, &own.project_id));
        let usual = Usual {
            wanted: wanted.as_ref(),
            last: last.as_ref(),
        };
        self.choosing.go_to(HostId(self.now.host.clone()));
        self.choosing.follow_from(offer(&all), usual);
    }

    fn act(&mut self, step: &mut Step) {
        if let Some(hosts) = step.hosts.take() {
            self.now.hosts = hosts;
        }
        if let Some(host) = &step.host {
            self.now.host.clone_from(host);
        }
        if let Some(id) = &step.project {
            let all = self.candidates(&self.now.host);
            match all.all.iter().find(|own| option_id(own) == *id) {
                Some(project) => self.choosing.pick(project),
                None => self.choosing.pick_no_project(offer(&all), None),
            }
        }
        self.settle();
    }

    fn sees(&self) -> Sees {
        let all = self.candidates(&self.now.host);
        let (choice, project) = match self.choosing.choice(offer(&all)) {
            Choice::Project(project) => (option_id(&project), Some(project)),
            Choice::Gone(project) => (option_id(&project), None),
            Choice::NoProject => ("no-project".into(), None),
            Choice::Nothing => (String::new(), None),
        };
        let projects = all.all.iter().map(|own| (option_id(own), own.name.clone()));
        let no_project = ("no-project".into(), "No project".into());
        Sees {
            choice,
            id: project.as_ref().map(|own| own.id.clone()),
            folder: project.map(|own| own.folder),
            projects: std::iter::once(no_project).chain(projects).collect(),
        }
    }
}

fn offer(projects: &Candidates) -> Offer<'_> {
    Offer {
        projects,
        is_complete: true,
        has_no_project: true,
    }
}

#[test]
fn the_same_project_is_taken_on_another_daemon_as_in_the_original() {
    let mut count = 0;
    for (story, line) in include_str!("original-new-workspace-projects.jsonl")
        .lines()
        .enumerate()
    {
        let Story { start, steps } = serde_json::from_str(line).unwrap();
        let mut page = Page::new(start);
        for (at, mut step) in steps.into_iter().enumerate() {
            page.act(&mut step);
            assert_eq!(page.sees(), step.sees, "story {story}, step {at}");
        }
        count += 1;
    }
    assert_eq!(count, 80);
}
