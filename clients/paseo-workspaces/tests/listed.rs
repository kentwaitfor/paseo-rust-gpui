//! Lists random workspaces, which has to give the list of the original app.
//!
//! `clients/compare/record-workspaces.mjs` made them.

use std::collections::BTreeMap;

use paseo_client::chat::Time;
use paseo_client::directory::{Agent, OpenTurn, Placement, Turn};
use paseo_protocol::{
    AgentSnapshotPayload, CreationSnapshotWorkspace, WorkspaceLabelDefinition,
    WorkspaceProjectDescriptorPayload,
};
use paseo_workspaces::switcher::Direction;
use paseo_workspaces::{
    Abilities, Access, Activities, Arrangement, Body, Catalog, ChangeState, Checks, ChecksDisplay,
    Detail, Empty, Filter, Fold, Group, GroupKey, Grouping, Host, HostId, LabelName, Labelled,
    List, Order, ProjectKey, Row, RowItem, RowItems, Rows, Shown, Sort, State, TitleSource, Told,
    Workspace, WorkspaceKey, list,
};
use serde::Deserialize;
use serde_json::{Value, json};

#[derive(Deserialize)]
struct Story {
    seed: u64,
    hosts: Vec<HostSaid>,
    /// Of each workspace.
    facts: Vec<Value>,
    looks: Vec<Look>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct HostSaid {
    id: String,
    projects: Vec<WorkspaceProjectDescriptorPayload>,
    workspaces: Vec<CreationSnapshotWorkspace>,
    /// Its catalog.
    labels: Vec<WorkspaceLabelDefinition>,
    is_online: bool,
    /// One after the other.
    agents: Vec<Vec<AgentSnapshotPayload>>,
    has_told: bool,
    is_connected: bool,
    has_times: bool,
    adds_workspaces: bool,
    adds_loose: bool,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Look {
    group_mode: String,
    workspace_sort: String,
    show_background: bool,
    folded: Folded,
    whole: Vec<String>,
    selected: Option<String>,
    host_filter: Vec<String>,
    project_filter: Vec<String>,
    /// By the keys of the labels. The empty one is for workspaces without a label.
    label_filter: Vec<String>,
    display: Display,
    order: OrderSaid,
    shown: Value,
    reached: Value,
}

#[derive(Deserialize)]
struct Display {
    items: Vec<String>,
    checks: String,
    title: String,
}

#[derive(Deserialize)]
struct Folded {
    pinned: bool,
    workspaces: bool,
    projects: Vec<String>,
    groups: Vec<String>,
}

#[derive(Deserialize)]
struct OrderSaid {
    projects: Vec<String>,
    pinned: Vec<String>,
    workspaces: BTreeMap<String, Vec<String>>,
}

fn activities(host: &HostSaid) -> Activities {
    let mut activities = Activities::default();
    for agents in &host.agents {
        let agent = |said: &AgentSnapshotPayload| Agent {
            turn: match said.active_turn {
                Some(Some(_)) => Turn::Open(OpenTurn::default()),
                _ => Turn::default(),
            },
            said: said.clone(),
            placement: Placement::Unsaid,
            stopping: None,
        };
        let agents: Vec<_> = agents.iter().map(agent).collect();
        activities.follow(agents.iter(), &HostId(host.id.clone()));
    }
    activities
}

fn key(text: &str) -> WorkspaceKey {
    let (host, id) = text.split_once(':').unwrap();
    WorkspaceKey {
        host: HostId(host.into()),
        id: id.into(),
    }
}

fn keys(texts: &[String]) -> Vec<WorkspaceKey> {
    texts.iter().map(|text| key(text)).collect()
}

/// A group of the original, by its name there.
fn fold(name: &str) -> Fold {
    let state = State::ALL.into_iter().find(|state| state.word() == name);
    Fold::Group(match (name, state) {
        ("pinned", _) => return Fold::Pinned,
        ("no-project", _) => GroupKey::NoProject,
        ("all", _) => GroupKey::All,
        (_, Some(state)) => GroupKey::State(state),
        _ => GroupKey::Project(ProjectKey(name.into())),
    })
}

fn arrangement(look: &Look) -> Arrangement {
    let mut own = Arrangement::default();
    own.group_by(match &*look.group_mode {
        "project" => Grouping::Project,
        "status" => Grouping::State,
        _ => Grouping::None,
    });
    own.sort = match &*look.workspace_sort {
        "manual" => Sort::Manual,
        "created" => Sort::Created,
        "lastPrompt" => Sort::LastPrompt,
        "status" => Sort::State,
        _ => Sort::StateChange,
    };
    own.shows_background = look.show_background;
    let Folded {
        pinned,
        workspaces,
        projects,
        groups,
    } = &look.folded;
    own.folded.extend(pinned.then_some(Fold::Pinned));
    own.folded.extend(workspaces.then_some(Fold::Workspaces));
    own.folded
        .extend(projects.iter().chain(groups).map(|name| fold(name)));
    for name in &look.whole {
        own.toggle_whole(fold(name));
    }
    let label = |key: &String| match LabelName::new(key) {
        Some(name) => Labelled::With(name.key()),
        None => Labelled::Not,
    };
    let projects = |order: &[String]| order.iter().cloned().map(ProjectKey).collect();
    own.filter = Filter {
        hosts: look.host_filter.iter().cloned().map(HostId).collect(),
        projects: projects(&look.project_filter),
        labels: look.label_filter.iter().map(label).collect(),
    };
    let workspaces = look.order.workspaces.iter();
    own.order = Order {
        projects: projects(&look.order.projects),
        pinned: keys(&look.order.pinned),
        workspaces: workspaces
            .map(|(project, own)| (ProjectKey(project.clone()), keys(own)))
            .collect(),
    };
    own
}

fn choices(list: &List, arrangement: &Arrangement) -> Value {
    let own = &list.choices;
    let projects = own.projects.iter();
    let projects = projects.map(|(key, name)| json!([key.0, name]));
    let labels = own.filter.labels.iter();
    let labels = labels.map(|label| match label {
        Labelled::Not => json!(""),
        Labelled::With(key) => json!(key.as_str()),
    });
    let sorts = Sort::offered(arrangement.grouping()).iter();
    let needy = sorts.clone().filter(|sort| sort.needs_times());
    json!({
        "projects": projects.collect::<Vec<_>>(),
        "activeProjects": own.filter.projects.iter().map(|key| &key.0).collect::<Vec<_>>(),
        "activeLabels": labels.collect::<Vec<_>>(),
        "hasTimes": own.has_times,
        "sort": arrangement.shown_sort().map(Sort::word),
        "sorts": sorts.map(|sort| sort.word()).collect::<Vec<_>>(),
        "needTimes": needy.map(|sort| sort.word()).collect::<Vec<_>>(),
    })
}

fn display(display: &Display) -> Shown {
    let mut items = RowItems::default();
    for item in RowItem::ALL {
        if items.has(item) != display.items.iter().any(|name| name == item.word()) {
            items.toggle(item);
        }
    }
    let mut checks = ChecksDisplay::ALL.into_iter();
    Shown {
        title: match &*display.title {
            "title" => TitleSource::Title,
            _ => TitleSource::Branch,
        },
        items,
        checks: checks.find(|own| own.word() == display.checks).unwrap(),
        ..Shown::default()
    }
}

/// The title, and what is below it.
fn details(row: &Row, shown: &Shown) -> Value {
    let own = &row.workspace;
    let mut all = vec![json!(own.key.to_string()), json!(shown.title(own))];
    all.extend(shown.details(row).into_iter().map(|detail| match detail {
        Detail::Branch(name) => json!(["branch", name]),
        Detail::Project(name) => json!(["project", name]),
        Detail::Change(_) => json!(["changeRequest", null]),
        Detail::Checks { has_text, .. } => json!(["checks", has_text]),
        Detail::Service(_) => json!(["services", null]),
        Detail::Labels(labels) => {
            let names = labels.iter().map(|label| label.name.as_str());
            json!(["labels", names.collect::<Vec<_>>()])
        }
    }));
    all.into()
}

fn row(row: &Row) -> Value {
    json!({ "key": row.workspace.key.to_string(), "project": row.project })
}

/// What is the same for a section and a group.
fn part(title: Option<&str>, is_folded: bool, rows: &Rows) -> Value {
    let more = rows
        .more
        .map(|more| json!({ "isOpen": more.is_open, "hidden": more.hidden }));
    json!({
        "title": title, "isFolded": is_folded, "state": null, "canAdd": false, "offersFirst": false,
        "empty": null, "leading": rows.leading.as_ref().map(row),
        "rows": rows.shown.iter().map(row).collect::<Vec<_>>(), "more": more, "groups": [],
    })
}

fn group(group: &Group) -> Value {
    let mut own = part(group.title.as_deref(), group.is_folded, &group.rows);
    own["state"] = json!(group.state.map(State::word));
    own["canAdd"] = json!(group.can_add);
    own["offersFirst"] = json!(group.offers_first());
    own
}

fn sections(list: &List) -> Value {
    let pinned = list.pinned.iter();
    let pinned = pinned.map(|own| part(Some("Pinned"), own.is_folded, &own.rows));
    let is_folded = list.workspaces.is_folded;
    let section = |rows| part(Some("Workspaces"), is_folded, rows);
    let none = Rows::default();
    let workspaces = match &list.workspaces.body {
        Body::Folded(rows) => section(rows),
        Body::Empty(empty) => {
            let mut own = section(&none);
            own["empty"] = json!(match empty {
                Empty::Loading => "loading",
                Empty::NoProjects => "addOrImport",
                Empty::Hidden => "clearFilters",
            });
            own
        }
        Body::Groups(groups) => {
            let mut own = section(&none);
            own["groups"] = groups.iter().map(group).collect();
            own
        }
    };
    pinned.chain([workspaces]).collect()
}

fn facts(own: &Workspace) -> Value {
    let change = own.change.as_ref().map(|change| {
        let checks = change.checks.map(|checks| match checks {
            Checks::Passed => json!("passed"),
            Checks::Failed => json!("failed"),
            Checks::Running { done, of } => json!([done, of]),
        });
        let state = match change.state {
            ChangeState::Open => "open",
            ChangeState::Merged => "merged",
            ChangeState::Closed => "closed",
        };
        json!({ "number": change.number, "state": state, "checks": checks })
    });
    let service = own.service.as_ref();
    let service = service.map(|service| json!([service.name, service.is_healthy]));
    json!({
        "key": own.key.to_string(), "name": own.name, "state": own.state.word(),
        "since": own.since.map(|Time(time)| time), "branch": own.branch, "waits": own.waits_for,
        "heartbeats": own.heartbeats, "service": service, "change": change,
    })
}

fn rows(list: &List) -> Vec<&Row> {
    let pinned = list.pinned.iter().map(|pinned| &pinned.rows);
    let others: Vec<&Rows> = match &list.workspaces.body {
        Body::Folded(rows) => vec![rows],
        Body::Empty(_) => vec![],
        Body::Groups(groups) => groups.iter().map(|group| &group.rows).collect(),
    };
    let rows = pinned.chain(others);
    let rows = rows.flat_map(|rows| rows.leading.iter().chain(&rows.shown));
    rows.collect()
}

fn play_all(stories: &str) {
    let mut wrong = vec![];
    let mut count = 0;
    let nothing = std::collections::BTreeSet::new();
    for story in stories.lines() {
        let Story {
            seed,
            hosts,
            facts: known,
            looks,
        } = serde_json::from_str(story).unwrap();
        let kept: Vec<_> = hosts
            .iter()
            .map(|host| {
                let access = match host.is_online {
                    true => Access::Online { has_failed: false },
                    false => Access::Offline,
                };
                let labels = Catalog::new(&host.labels, access);
                (HostId(host.id.clone()), activities(host), labels)
            })
            .collect();
        let shown = hosts
            .iter()
            .zip(&kept)
            .map(|(host, (id, activities, labels))| Host {
                id,
                name: &id.0,
                told: host.has_told.then(|| Told {
                    projects: host.projects.iter().collect(),
                    workspaces: host.workspaces.iter().collect(),
                }),
                activities,
                is_connected: host.is_connected,
                // Until a daemon has told of its workspaces, it does not count.
                has_times: host.has_times || !host.has_told,
                adds_workspaces: host.adds_workspaces,
                archiving: &nothing,
                removing: &nothing,
                adds_loose_workspaces: host.adds_loose,
                can: Abilities::default(),
                labels,
            });
        let shown: Vec<_> = shown.collect();
        for (at, look) in looks.iter().enumerate() {
            count += 1;
            let mut arrangement = arrangement(look);
            let selected = look.selected.as_deref().map(key);
            let list = list(&shown, &mut arrangement, selected.as_ref());
            let mut compare = |what: &str, ours: &Value, theirs: &Value| {
                if ours != theirs {
                    wrong.push(format!(
                        "{seed}/{at} {what}\n   ours {ours}\n theirs {theirs}"
                    ));
                }
            };
            let theirs = &look.shown;
            compare("list", &sections(&list), &theirs["sections"]);
            compare("choices", &choices(&list, &arrangement), &theirs["choices"]);
            let shown_in_rows = display(&look.display);
            let own = rows(&list)
                .into_iter()
                .map(|row| details(row, &shown_in_rows));
            compare("details", &own.collect(), &theirs["details"]);
            for row in rows(&list) {
                let ours = facts(&row.workspace);
                let theirs = known.iter().find(|own| own["key"] == ours["key"]);
                compare("row", &ours, theirs.unwrap_or(&Value::Null));
            }
            let to = |key: Option<&WorkspaceKey>| key.map(ToString::to_string);
            let all: Vec<_> = list.reached().map(|own| to(Some(own))).collect();
            let numbered = (1..=9).map(|number| to(list.numbered(number)));
            let shown = (1..=9).map(|number| all.get(number - 1).cloned().flatten());
            assert!(numbered.eq(shown));
            for (at, own) in list.reached().enumerate() {
                assert_eq!(list.number(own), (at < 9).then_some(at + 1));
            }
            let beside = |direction| to(list.beside(selected.as_ref(), direction));
            let reached = json!({
                "all": all, "next": beside(Direction::Next), "previous": beside(Direction::Previous),
            });
            compare("reached", &reached, &look.reached);
            let order = &arrangement.order;
            let texts = |keys: &[WorkspaceKey]| {
                json!(keys.iter().map(ToString::to_string).collect::<Vec<_>>())
            };
            let own = json!(
                order
                    .projects
                    .iter()
                    .map(ToString::to_string)
                    .collect::<Vec<_>>()
            );
            compare("order of projects", &own, &theirs["projects"]);
            let own = order.workspaces.iter().filter(|(_, own)| !own.is_empty());
            let own: serde_json::Map<_, _> = own
                .map(|(key, own)| (key.to_string(), texts(own)))
                .collect();
            let mut others = theirs["workspaces"].as_object().unwrap().clone();
            others.retain(|_, own| own != &json!([]));
            compare("order of workspaces", &own.into(), &others.into());
        }
    }
    assert!(count > 0);
    let first = wrong.iter().take(4).cloned().collect::<Vec<_>>();
    assert!(
        wrong.is_empty(),
        "{} of {count} differ:\n{}",
        wrong.len(),
        first.join("\n")
    );
}

#[test]
fn lists_what_the_original_lists() {
    play_all(include_str!("original-lists.jsonl"));
}

/// `PASEO_LISTS=<file from record-workspaces.mjs> cargo test -p paseo-workspaces -- --ignored`
#[test]
#[ignore = "needs a recording"]
fn lists_what_the_original_lists_in_more_stories() {
    play_all(&std::fs::read_to_string(std::env::var("PASEO_LISTS").unwrap()).unwrap());
}
