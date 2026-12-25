//! Goes through random stories of adding a project, which has to show the same as the original app.
//!
//! `clients/compare/record-adding.mjs` made them.

use paseo_workspaces::HostId;
use paseo_workspaces::adding::{
    Abilities, Adding, Answer, Known, Notice, Page, Protocol, Question, Repository, Row, Search,
    Step, Target, Wanted, Way, Wish, locations,
};
use serde::Deserialize;
use serde_json::{Value, json};

#[derive(Deserialize)]
struct Story {
    recent: Vec<String>,
    remembered: Option<String>,
    hosts: Vec<Host>,
    preferred: Option<String>,
    shown: Value,
    steps: Vec<Stepped>,
    locations: Locations,
}

#[derive(Deserialize)]
struct Stepped {
    step: Value,
    shown: Value,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Host {
    server_id: String,
    label: String,
    online: bool,
    can_add_project: bool,
    can_browse: bool,
    can_clone_github_repositories: bool,
    can_search_github_repositories: bool,
    can_create_directory: bool,
}

#[derive(Deserialize)]
struct Locations {
    chosen: String,
    typed: String,
    found: Vec<String>,
    locations: Vec<(String, bool)>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Found {
    id: String,
    name_with_owner: String,
    clone_url: String,
    description: Option<String>,
}

fn read<T: serde::de::DeserializeOwned>(value: &Value) -> T {
    serde_json::from_value(value.clone()).unwrap()
}

fn targets(hosts: &Value) -> Vec<Target> {
    read::<Vec<Host>>(hosts).into_iter().map(target).collect()
}

fn target(host: Host) -> Target {
    Target {
        id: HostId(host.server_id),
        name: host.label,
        is_online: host.online,
        can: Abilities {
            adds: host.can_add_project,
            browses: host.can_browse,
            clones: host.can_clone_github_repositories,
            searches_repositories: host.can_search_github_repositories,
            creates_folders: host.can_create_directory,
        },
    }
}

fn way(name: &Value) -> Way {
    match name.as_str().unwrap() {
        "existing" => Way::Existing,
        "clone" => Way::Clone,
        _ => Way::NewFolder,
    }
}

/// The last question of each kind. The original asks the same.
#[derive(Default)]
struct Asked {
    folders: Option<Question>,
    repositories: Option<Question>,
}

impl Asked {
    fn follow(&mut self, adding: &mut Adding) {
        match adding.search() {
            Some(Wanted::Folders(question)) => self.folders = Some(question),
            Some(Wanted::Repositories(question)) => self.repositories = Some(question),
            None => {}
        }
        assert_eq!(adding.search(), None, "it asks once");
    }
}

fn answer<T, U>(
    search: &mut Search<T>,
    question: Option<&Question>,
    said: &Value,
    read_one: impl Fn(U) -> T,
) where
    U: serde::de::DeserializeOwned,
{
    let Some(question) = question else { return };
    let answer = if said.is_null() {
        Answer::Failed
    } else {
        let found = read::<Vec<U>>(&said["items"]).into_iter().map(read_one);
        Answer::Found(found.collect(), read(&said["error"]))
    };
    search.answer(question.clone(), answer);
}

#[test]
fn it_shows_the_same_as_the_original() {
    let stories = match std::env::var("PASEO_ADDING") {
        Ok(file) => std::fs::read_to_string(file).unwrap(),
        Err(_) => include_str!("original-adding.jsonl").to_owned(),
    };
    for (number, line) in stories.lines().enumerate() {
        let story: Story = serde_json::from_str(line).unwrap();
        let known = Known {
            projects: &story.recent,
            last_location: story.remembered.as_deref(),
        };
        let hosts = story.hosts.into_iter().map(target).collect();
        let mut adding = Adding::new(hosts, story.preferred.map(HostId).as_ref());
        let mut asked = Asked::default();
        asked.follow(&mut adding);
        assert_eq!(shown(&adding, known), story.shown, "{number}");
        let mut attempt = None;
        for (
            at,
            Stepped {
                step,
                shown: wanted,
            },
        ) in story.steps.iter().enumerate()
        {
            let value = &step[1];
            match step[0].as_str().unwrap() {
                "text" => adding.set_text(value.as_str().unwrap()),
                "pause" => adding.pause(),
                "answer" => match adding.way() {
                    Way::Existing => {
                        let question = asked.folders.as_ref();
                        answer(&mut adding.folders, question, value, |path: String| path);
                    }
                    Way::Clone => {
                        let question = asked.repositories.as_ref();
                        answer(&mut adding.repositories, question, value, |found: Found| {
                            let Found {
                                id,
                                name_with_owner,
                                clone_url,
                                description,
                            } = found;
                            Repository::found(id, name_with_owner, clone_url, description)
                        });
                    }
                    Way::NewFolder => {}
                },
                "tab" => adding.choose_way(way(value)),
                "host" => adding.choose_target(&HostId(read(value))),
                "hosts" => adding.set_targets(targets(value)),
                "location" => adding.set_location(value.as_str().unwrap()),
                "row" => adding.pick(value.as_str().unwrap()),
                "move" => {
                    let next = value == "next";
                    adding.step(if next { Step::Next } else { Step::Previous }, known);
                }
                "submit" => {
                    if let Some((begun, _)) = adding.submit(known) {
                        attempt = Some(begun);
                    }
                }
                "fail" => {
                    if let Some(attempt) = attempt.filter(|attempt| adding.is_current(*attempt)) {
                        adding.fail(attempt, value.as_str().unwrap().to_owned());
                    }
                }
                other => panic!("{other}"),
            }
            asked.follow(&mut adding);
            let steps = || story.steps[..=at].iter().map(|step| step.step.to_string());
            assert_eq!(
                shown(&adding, known),
                *wanted,
                "{number}: {}",
                steps().collect::<Vec<_>>().join("\n")
            );
        }
        let Locations {
            chosen,
            typed,
            found,
            locations: wanted,
        } = story.locations;
        let folders = locations(&chosen, &story.recent, &found, &typed).into_iter();
        let folders: Vec<_> = folders.map(|one| (one.path, one.is_typed)).collect();
        assert_eq!(folders, wanted, "{number}: {chosen} {typed}");
    }
}

fn shown(adding: &Adding, known: Known<'_>) -> Value {
    let Page {
        rows,
        active,
        notice,
        unavailable,
        location,
        wrong_name,
        button,
        wish,
    } = adding.page(known);
    let row = |Row { id, title, about }| json!([id, title, about]);
    let offline = adding.target().is_some_and(|target| !target.is_online);
    json!({
        "host": adding.target().map(|target| &target.id.0),
        "choices": adding.targets().map(|target| &target.id.0).collect::<Vec<_>>(),
        "tab": match adding.way() {
            Way::Existing => "existing",
            Way::Clone => "clone",
            Way::NewFolder => "new-folder",
        },
        "rows": rows.into_iter().map(row).collect::<Vec<_>>(),
        "active": active,
        "notice": notice.map(|notice| match notice {
            Notice::Pending => json!(["pending", "Searching..."]),
            Notice::Empty(text) => json!(["empty", text]),
            Notice::Problem(text) => json!(["error", text]),
        }),
        "unavailable": unavailable,
        "location": location,
        "wrongName": wrong_name,
        "button": button,
        "wish": wish.map(|wish| match wish {
            Wish::Open { path } => json!(["open", path]),
            Wish::Clone { address, protocol, location } => json!(["clone", address, protocol.map(|one| match one {
                Protocol::Https => "https",
                Protocol::Ssh => "ssh",
            }), location]),
            Wish::Create { name, location } => json!(["create", name, location]),
        }),
        "isRunning": adding.is_running(),
        "failure": adding.problem().filter(|problem| !offline || !problem.ends_with(" is offline")),
    })
}
