//! Searches in the archives of random hosts, which has to list what the original lists, and to ask
//! the hosts the same.
//!
//! `clients/compare/record-archive.mjs` made them.

use std::collections::HashMap;
use std::rc::Rc;

use paseo_archive::{
    Agent, AgentPage, ArchivedAgent, Before, Found, History, Host, Known, Latest, LatestWorkspace,
    Lists, Pages, PastAgent, Pause, Place, Preview, Scope, Search, Source, Ticket, Wants,
    Workspace, WorkspacePage,
};
use serde::Deserialize;
use serde_json::{Value, json};

#[derive(Deserialize)]
struct Story {
    archived: Vec<Put>,
    places: Vec<Open>,
    loose: Vec<Loose>,
    start: Start,
    steps: Vec<Step>,
}

#[derive(Deserialize)]
struct Start {
    #[serde(rename = "previewAll")]
    preview_all: bool,
    world: World,
}

/// An archived workspace.
#[derive(Deserialize)]
struct Put {
    host: String,
    id: String,
    name: String,
    project: Option<String>,
    project_id: Option<String>,
    branch: Option<String>,
    at: i64,
    agents: Vec<Inside>,
    background: bool,
}

#[derive(Deserialize)]
struct Inside {
    id: String,
    title: Option<String>,
    provider: String,
}

#[derive(Deserialize)]
struct Open {
    host: String,
    id: String,
    background: bool,
}

/// An archived agent of an open workspace.
#[derive(Deserialize)]
struct Loose {
    host: String,
    workspace: String,
    id: String,
    title: Option<String>,
    provider: String,
    at: i64,
}

#[derive(Deserialize)]
struct World {
    hosts: Vec<Told>,
    workspaces: HashMap<String, ToldWorkspaces>,
    agents: HashMap<String, ToldAgents>,
    back: Vec<String>,
    back_agents: Vec<String>,
}

#[derive(Deserialize)]
struct Told {
    id: String,
    online: bool,
    workspaces: String,
    lists_agents: bool,
    tells_latest: bool,
}

#[derive(Deserialize)]
struct ToldWorkspaces {
    rows: Vec<String>,
    old: i64,
    every: i64,
    is_all: bool,
}

#[derive(Deserialize)]
struct ToldAgents {
    rows: Vec<String>,
    is_all: bool,
}

#[derive(Deserialize)]
struct Step {
    does: Does,
    sees: Value,
}

#[derive(Deserialize)]
#[serde(untagged)]
enum Does {
    Ask {
        ask: Asks,
    },
    Fails {
        fails: Value,
        reason: String,
    },
    Workspaces {
        answers: Value,
        rows: Vec<String>,
        olds: Vec<i64>,
        has_more: bool,
    },
    Agents {
        answers: Value,
        rows: Vec<String>,
        after: Option<String>,
    },
    History {
        answers: Value,
        past: Vec<Past>,
    },
    Older {
        older: String,
    },
    Waits {
        waits: u32,
    },
    World {
        world: World,
    },
}

#[derive(Deserialize)]
struct Asks {
    typed: String,
    background: bool,
    agents_of: Option<[String; 2]>,
}

#[derive(Deserialize)]
struct Past {
    id: String,
    title: Option<String>,
    provider: String,
    workspace: Option<String>,
    workspace_name: Option<String>,
    project: String,
    project_id: String,
    branch: Option<String>,
    folder: String,
    active: i64,
    archived: Option<i64>,
}

/// What the app knows in the story.
struct App {
    archived: Vec<Put>,
    places: Vec<Open>,
    loose: Vec<Loose>,
    world: World,
}

fn place(host: &str, workspace: &str) -> Place<String> {
    Place {
        host: host.into(),
        workspace: workspace.into(),
    }
}

/// One of many that the recording does not list.
fn old(at: i64) -> Rc<Workspace<String>> {
    const START: i64 = 1_767_225_600_000;
    Rc::new(Workspace {
        place: place("h1", &format!("old{at}")),
        name: format!("old {at}"),
        project: None,
        project_id: None,
        branch: None,
        archived_at: START - at * 1000,
        agents: vec![],
    })
}

/// The recording has the time as a number.
fn before(workspace: &Workspace<String>) -> Before {
    Before {
        archived_at: workspace.archived_at.to_string(),
        workspace: workspace.place.workspace.clone(),
    }
}

impl App {
    fn put(&self, id: &str) -> &Put {
        self.archived.iter().find(|one| one.id == id).unwrap()
    }

    fn workspace(&self, id: &str) -> Rc<Workspace<String>> {
        let one = self.put(id);
        let agents = one.agents.iter().map(|agent| Agent {
            id: agent.id.clone(),
            title: agent.title.clone(),
            provider: agent.provider.clone(),
        });
        Rc::new(Workspace {
            place: place(&one.host, &one.id),
            name: one.name.clone(),
            project: one.project.clone(),
            project_id: one.project_id.clone(),
            branch: one.branch.clone(),
            archived_at: one.at,
            agents: agents.map(Rc::new).collect(),
        })
    }

    fn agent(&self, id: &str) -> Rc<ArchivedAgent<String>> {
        let one = self.loose.iter().find(|one| one.id == id).unwrap();
        Rc::new(ArchivedAgent {
            place: place(&one.host, &one.workspace),
            id: one.id.clone(),
            title: one.title.clone(),
            provider: one.provider.clone(),
            archived_at: one.at,
        })
    }
}

impl Known<String> for App {
    fn hosts(&self) -> Vec<Host<String>> {
        let online = self.world.hosts.iter().filter(|host| host.online);
        let hosts = online.map(|host| Host {
            id: host.id.clone(),
            workspaces: match host.workspaces.as_str() {
                "workspaces" => Lists::Workspaces,
                "history" => Lists::History,
                _ => Lists::Nothing,
            },
            lists_agents: host.lists_agents,
            tells_latest: host.tells_latest,
        });
        hosts.collect()
    }

    fn latest_workspaces(&self, host: &String) -> Option<Rc<Latest<LatestWorkspace<String>>>> {
        let told = self.world.workspaces.get(host)?;
        let own = told.rows.iter().map(|id| {
            let workspace = self.workspace(id);
            (workspace, self.put(id).background)
        });
        let olds = (0..told.old).map(|at| (old(at), at % told.every == 1));
        let rows = own
            .chain(olds)
            .map(|(workspace, background)| LatestWorkspace {
                before: before(&workspace),
                workspace,
                background,
            });
        Some(Rc::new(Latest {
            rows: rows.collect(),
            is_all: told.is_all,
        }))
    }

    fn latest_agents(
        &self,
        place: &Place<String>,
    ) -> Option<Rc<Latest<Rc<ArchivedAgent<String>>>>> {
        let key = format!("{}:{}", place.host, place.workspace);
        let told = self.world.agents.get(&key)?;
        Some(Rc::new(Latest {
            rows: told.rows.iter().map(|id| self.agent(id)).collect(),
            is_all: told.is_all,
        }))
    }

    fn has_workspace(&self, place: &Place<String>) -> bool {
        let key = format!("{}:{}", place.host, place.workspace);
        let is_open = |open: &Open| open.host == place.host && open.id == place.workspace;
        self.places.iter().any(is_open) || self.world.back.contains(&key)
    }

    fn has_agent(&self, _: &String, agent: &str) -> bool {
        self.world.back_agents.iter().any(|back| back == agent)
    }

    fn is_in_background(&self, place: &Place<String>) -> bool {
        let mut places = self.places.iter();
        places.any(|open| open.background && open.host == place.host && open.id == place.workspace)
    }
}

/// A question of the search in the words of the recording.
fn plain(wants: &Wants<String>) -> Value {
    match wants {
        Wants::Workspaces(query, _) => json!({
            "kind": "workspaces",
            "host": query.host,
            "typed": query.typed,
            "background": query.with_background,
            "before": query.before.as_ref().map(|before| {
                (before.archived_at.parse::<i64>().unwrap(), &before.workspace)
            }),
            "limit": query.limit,
        }),
        Wants::History { host, typed, .. } => {
            json!({ "kind": "history", "host": host, "typed": typed })
        }
        Wants::Agents(query, _) => json!({
            "kind": "agents",
            "host": query.place.host,
            "workspace": query.place.workspace,
            "typed": query.typed,
            "background": query.with_background,
            "after": query.after,
            "limit": query.limit,
        }),
    }
}

fn row(found: &Found<String>) -> String {
    match found {
        Found::Agent(agent) => {
            let Place { host, workspace } = &agent.place;
            format!("{host}:{workspace}/{}", agent.id)
        }
        Found::Workspace { workspace, through } => {
            let through = through.as_ref().map(|agent| format!(" by {}", agent.id));
            key(workspace) + &through.unwrap_or_default()
        }
    }
}

fn key(workspace: &Rc<Workspace<String>>) -> String {
    format!("{}:{}", workspace.place.host, workspace.place.workspace)
}

/// The recording leaves out the middle of a long list.
fn short(list: Vec<String>) -> Vec<String> {
    if list.len() <= 24 {
        return list;
    }
    let left_out = format!("and {} more", list.len() - 20);
    let (first, last) = (&list[..10], &list[list.len() - 10..]);
    [first, &[left_out], last].concat()
}

const fn name(source: Source) -> &'static str {
    match source {
        Source::Agents => "agents",
        Source::Workspaces => "workspaces",
    }
}

fn history(host: &Value, past: &[Past]) -> History<String> {
    let agents = past.iter().map(|one| PastAgent {
        id: one.id.clone(),
        title: one.title.clone(),
        provider: one.provider.clone(),
        workspace: one.workspace.clone(),
        workspace_name: one.workspace_name.clone(),
        project: Some(one.project.clone()),
        project_id: Some(one.project_id.clone()),
        branch: one.branch.clone(),
        folder: one.folder.clone(),
        last_active_at: one.active,
        archived_at: one.archived,
    });
    History {
        host: host["host"].as_str().unwrap().into(),
        agents: agents.collect(),
    }
}

/// What is asked, and how long a pause lasts already.
struct Played {
    search: Search<String>,
    open: Vec<Wants<String>>,
    pause: Option<(Pause, u32)>,
}

impl Played {
    /// Those that ask this, of which all but the last one are not wanted any more.
    fn take(&mut self, asked: &Value) -> Vec<Wants<String>> {
        self.open
            .extract_if(.., |wants| plain(wants) == *asked)
            .collect()
    }

    fn answer_workspaces(&mut self, asked: &Value, page: &WorkspacePage<String>, app: &App) {
        for wants in self.take(asked) {
            let Wants::Workspaces(_, ticket) = wants else {
                panic!("{asked} is about workspaces")
            };
            self.search.answer(ticket, Ok(page.clone()), app);
        }
    }

    fn wait(&mut self, mut time: u32) {
        time += self.pause.map_or(0, |(_, waited)| waited);
        if let Some((pause, waited)) = &mut self.pause {
            *waited = time;
            if u128::from(time) >= Search::<String>::PAUSE.as_millis() {
                self.search.go_on(*pause);
            }
        }
    }
}

fn play(story: Story) -> Result<(), String> {
    let mut app = App {
        archived: story.archived,
        places: story.places,
        loose: story.loose,
        world: story.start.world,
    };
    let preview = Preview::new(&app, story.start.preview_all);
    let mut played = Played {
        search: Search::new(&app),
        open: vec![],
        pause: None,
    };
    for (at, Step { does, sees }) in story.steps.into_iter().enumerate() {
        match does {
            Does::Ask { ask } => {
                let agents_of = ask.agents_of.map(|[host, id]| place(&host, &id));
                let scope = Scope {
                    with_background: ask.background,
                    agents_of,
                };
                played.search.ask(&ask.typed, scope, &app);
            }
            Does::Fails { fails, reason } => {
                fn fail<A: paseo_archive::Answer<String>>(
                    search: &mut Search<String>,
                    ticket: Ticket<A>,
                    reason: &str,
                    app: &App,
                ) {
                    search.answer(ticket, Err(reason.into()), app);
                }
                for wants in played.take(&fails) {
                    let search = &mut played.search;
                    match wants {
                        Wants::Workspaces(_, ticket) => fail(search, ticket, &reason, &app),
                        Wants::History { ticket, .. } => fail(search, ticket, &reason, &app),
                        Wants::Agents(_, ticket) => fail(search, ticket, &reason, &app),
                    }
                }
            }
            Does::Workspaces {
                answers,
                rows,
                olds,
                has_more,
            } => {
                let own = rows.iter().map(|id| app.workspace(id));
                let workspaces: Vec<_> = own.chain(olds.into_iter().map(old)).collect();
                let last = workspaces.last().map(|last| before(last));
                let page = WorkspacePage {
                    before: last.filter(|_| has_more),
                    workspaces,
                };
                played.answer_workspaces(&answers, &page, &app);
            }
            Does::Agents {
                answers,
                rows,
                after,
            } => {
                for wants in played.take(&answers) {
                    let Wants::Agents(_, ticket) = wants else {
                        panic!("{answers} is about agents")
                    };
                    let page = AgentPage {
                        agents: rows.iter().map(|id| app.agent(id)).collect(),
                        after: after.clone(),
                    };
                    played.search.answer(ticket, Ok(page), &app);
                }
            }
            Does::History { answers, past } => {
                for wants in played.take(&answers) {
                    let Wants::History { ticket, .. } = wants else {
                        panic!("{answers} is about the history")
                    };
                    let history = history(&answers, &past);
                    played.search.answer(ticket, Ok(history), &app);
                }
            }
            Does::Older { older } => played.search.load_older(if older == "all" {
                Pages::All
            } else {
                Pages::OnlyWorkspaces
            }),
            Does::Waits { waits } => played.wait(waits),
            Does::World { world } => {
                app.world = world;
                played.search.update(&app);
            }
        }
        let pause = played.search.pause();
        if pause != played.pause.map(|(pause, _)| pause) {
            played.pause = pause.map(|pause| (pause, 0));
        }
        let wants = played.search.take_wants();
        let search = &played.search;
        let failures = search.failures();
        let failures: Vec<_> = failures
            .map(|one| (name(one.source), &one.reason))
            .collect();
        let seen = json!({
            "wants": wants.iter().map(plain).collect::<Vec<_>>(),
            "rows": short(search.rows().map(row).collect()),
            "pending": search.is_pending(),
            "landed": search.has_landed(),
            "older": search.has_older(),
            "loads": search.loads_older(),
            "failures": failures,
            "preview": short(preview.rows(&app).map(key).collect()),
        });
        if seen != sees {
            return Err(format!("step {at}\n was {seen}\nnot {sees}"));
        }
        played.open.extend(wants);
    }
    Ok(())
}

#[test]
fn searches_as_the_original_does() {
    play_all(include_str!("original-searches.jsonl"));
}

/// Plays stories that were recorded with another seed.
#[test]
#[ignore = "needs a recording"]
fn searches_as_the_original_does_in_other_stories() {
    let file = std::env::var("PASEO_STORIES").expect("PASEO_STORIES names a file");
    play_all(&std::fs::read_to_string(file).unwrap());
}

fn play_all(stories: &str) {
    let mut wrong = vec![];
    for (at, line) in stories.lines().enumerate() {
        if let Err(what) = play(serde_json::from_str(line).unwrap()) {
            wrong.push(format!("story {at}, {what}"));
        }
    }
    assert!(wrong.is_empty(), "{} wrong\n{}", wrong.len(), wrong[0]);
}
