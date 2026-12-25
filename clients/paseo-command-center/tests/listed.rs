//! Types and turns in the command center, which has to list and mark what the original does.
//!
//! `clients/compare/record-command-center.mjs` made them.

use std::rc::Rc;

use paseo_command_center::{
    Agent, App, Archived, ArchivedAgent, Chooser, Direction, Entry, Expected, Group, Hit, Line,
    List, Look, Metrics, Move, Page, Rank, Row, RowId, ShowAll, Shown, Sublist, SublistName, Tab,
    Task, Title, View, Workspace, sort,
};
use serde::Deserialize;

#[derive(Debug, Clone, PartialEq, Eq)]
struct Sample;

impl App for Sample {
    type Key = String;
    type Action = ();
    type Icon = ();
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Story {
    workspaces: Vec<ToldWorkspace>,
    latest_archived: Vec<ToldWorkspace>,
    archived: Vec<ToldArchived>,
    entries: Vec<ToldEntry>,
    /// The ids of the entries.
    order: Vec<String>,
    visits: Vec<String>,
    current: Option<String>,
    show_background: bool,
    font_size: f32,
    is_compact: bool,
    up: bool,
    steps: Vec<Step>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ToldWorkspace {
    key: String,
    title: String,
    subtitle: String,
    change_request: Option<u64>,
    active_at: Option<i64>,
    agents: Vec<ToldAgent>,
    through: Option<String>,
    background: bool,
}

#[derive(Deserialize)]
struct ToldAgent {
    id: String,
    title: String,
    provider: String,
}

#[derive(Deserialize)]
#[serde(untagged)]
enum ToldArchived {
    Workspace(ToldWorkspace),
    Agent { key: String, agent: String },
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ToldEntry {
    id: String,
    group: String,
    group_rank: f32,
    rank: f32,
    keywords: Vec<String>,
    visibility: String,
    presentation: ToldLook,
    sublist: Option<ToldSublist>,
}

#[derive(Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
enum ToldLook {
    #[serde(rename_all = "camelCase")]
    Action {
        title: String,
        subtitle: Option<String>,
        value: Option<String>,
        section_title: Option<String>,
    },
    Choice {
        path: Vec<String>,
        selected: bool,
    },
}

#[derive(Deserialize)]
struct ToldSublist {
    id: String,
    title: String,
    placeholder: String,
    #[serde(default)]
    items: Vec<ToldEntry>,
}

#[derive(Deserialize)]
struct Step {
    #[serde(flatten)]
    act: Act,
    view: Seen,
    lines: Vec<serde_json::Value>,
    marked: Option<String>,
    pointer: bool,
    scrolls: Vec<f32>,
    taken: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(tag = "do", rename_all = "lowercase")]
enum Act {
    Open,
    Type,
    Turn,
    Arrive,
    Move { to: String, did: bool },
    Confirm,
    Point,
    Resize { height: f32 },
    Scroll { offset: f32 },
}

#[derive(Deserialize)]
struct Seen {
    page: String,
    query: String,
    archived: usize,
    agents: bool,
    files: Vec<String>,
    arrives: String,
}

fn workspace(told: ToldWorkspace) -> Hit<Sample> {
    let agents = told.agents.into_iter().map(|agent| {
        Rc::new(Agent {
            id: agent.id,
            title: agent.title,
            provider: agent.provider,
        })
    });
    let agents: Vec<_> = agents.collect();
    let through = told.through.as_ref();
    let through = through.and_then(|id| agents.iter().find(|agent| agent.id == *id).cloned());
    let workspace = Rc::new(Workspace {
        key: told.key,
        title: told.title,
        subtitle: told.subtitle,
        change_request: told.change_request,
        active_at: told.active_at,
        agents,
        background: told.background,
    });
    Hit { workspace, through }
}

fn archived(told: ToldArchived) -> Archived<Sample> {
    match told {
        ToldArchived::Workspace(told) => Archived::Workspace(workspace(told)),
        ToldArchived::Agent { key, agent } => Archived::Agent(Rc::new(ArchivedAgent {
            workspace: "one:w".into(),
            id: key,
            provider: "claude".into(),
            title: agent,
            archived_at: 0,
        })),
    }
}

fn entry(told: ToldEntry) -> Rc<Entry<Sample>> {
    let rank = |rank: f32| Rank::tenths((rank * 10.).round() as i32);
    Rc::new(Entry {
        // The original puts the name of the part of the app before it.
        id: format!("s:{}", told.id),
        group: Group {
            rank: rank(told.group_rank),
            name: told.group,
        },
        rank: rank(told.rank),
        keywords: told.keywords,
        shown: match &*told.visibility {
            "always" => Shown::Always,
            _ => Shown::WhenTyped,
        },
        look: match told.presentation {
            ToldLook::Action {
                title,
                subtitle,
                value,
                section_title,
            } => Look::Action {
                section: section_title,
                title,
                subtitle,
                value,
            },
            ToldLook::Choice { path, selected } => Look::Choice {
                path,
                chosen: selected,
            },
        },
        icon: None,
        task: told.sublist.map_or(Task::Run(()), |list| {
            Task::Open(Rc::new(Sublist {
                name: match &*list.id {
                    "files" => SublistName::Files,
                    _ => SublistName::Models,
                },
                title: list.title,
                placeholder: list.placeholder,
                entries: list.items.into_iter().map(entry).collect(),
            }))
        }),
    })
}

fn tab(name: &str) -> Option<Tab> {
    Some(match name {
        "all" => Tab::All,
        "workspaces" => Tab::Workspaces,
        "archived" => Tab::Archived,
        "actions" => Tab::Actions,
        _ => return None,
    })
}

fn title(title: &Title) -> &str {
    match title {
        Title::RecentWorkspaces => "recentWorkspaces",
        Title::Workspaces => "workspaces",
        Title::RecentlyArchived => "recentlyArchived",
        Title::Archived => "archived",
        Title::ArchivedWorkspaces => "archivedWorkspaces",
        Title::MoreArchivedWorkspaces => "moreArchivedWorkspaces",
        Title::ArchivedAgents => "archivedAgents",
        Title::MoreArchivedAgents => "moreArchivedAgents",
        Title::Files => "files",
        Title::Entries(title) => title,
    }
}

fn name(id: &RowId<Sample>) -> String {
    match id {
        RowId::Workspace(key) => format!("workspace:{key}"),
        RowId::Agent(_, id) => format!("archived-agent:{id}"),
        RowId::File(path) => format!("file:{path}"),
        RowId::Entry(id) => id.clone(),
        RowId::ShowAll(ShowAll::Workspaces) => "show-all-archived".into(),
        RowId::ShowAll(ShowAll::Agents) => "show-all-archived-agents".into(),
    }
}

fn lines(list: &List<Sample>) -> Vec<serde_json::Value> {
    let lines = list.lines().iter().zip(list.offsets().windows(2));
    let lines = lines.map(|(line, offsets)| {
        let height = (offsets[1] - offsets[0]) as i64;
        match line {
            Line::Title {
                title: own,
                has_divider,
                ..
            } => serde_json::json!([own.as_ref().map(title), has_divider, height]),
            Line::Row(row) => {
                let through = match row {
                    Row::Workspace(hit) | Row::Archived(Archived::Workspace(hit)) => {
                        hit.through.as_ref().map(|agent| &agent.id)
                    }
                    _ => None,
                };
                serde_json::json!([name(&row.id()), through, height])
            }
        }
    });
    lines.collect()
}

fn play(story: Story) -> usize {
    let mut entries: Vec<_> = story.entries.into_iter().map(entry).collect();
    sort(&mut entries);
    let order: Vec<_> = entries.iter().map(|entry| &entry.id).collect();
    assert_eq!(order, story.order.iter().collect::<Vec<_>>());
    let all = |told: Vec<ToldWorkspace>| -> Vec<_> {
        told.into_iter()
            .map(|one| workspace(one).workspace)
            .collect()
    };
    let workspaces = all(story.workspaces);
    let latest_archived = all(story.latest_archived);
    let archived: Vec<_> = story.archived.into_iter().map(archived).collect();
    let sublist = |id: &str| {
        let lists = entries.iter().filter_map(|entry| entry.opens());
        let is_files = id == "files";
        let mut lists = lists.filter(|list| (list.name == SublistName::Files) == is_files);
        Page::Sublist(lists.next().unwrap())
    };
    let metrics = Metrics::new(story.font_size, story.is_compact);
    let direction = if story.up {
        Direction::Up
    } else {
        Direction::Down
    };

    let mut chooser = Chooser::default();
    let mut taken_count = 0;
    for (index, step) in story.steps.into_iter().enumerate() {
        let Step {
            act, view: seen, ..
        } = step;
        let mut to = None;
        let mut taken = None;
        match &act {
            Act::Open | Act::Arrive => {}
            Act::Type => chooser.type_text(&*seen.query),
            Act::Turn => to = chooser.turn(),
            Act::Move { to: step, did } => {
                let step = if step == "next" {
                    Move::Next
                } else {
                    Move::Previous
                };
                let (own, scrolls) = chooser.step(step);
                assert_eq!(own, *did, "step {index}");
                to = scrolls;
            }
            Act::Confirm => taken = chooser.confirm(),
            Act::Point => chooser.move_pointer(),
            Act::Resize { height } => to = chooser.resize(*height),
            Act::Scroll { offset } => {
                chooser.scroll_by_hand();
                chooser.scroll(*offset);
            }
        }
        let files: Vec<Rc<str>> = seen.files.iter().map(|path| Rc::from(&**path)).collect();
        let view = View {
            page: tab(&seen.page).map_or_else(|| sublist(&seen.page), Page::Tab),
            typed: &seen.query,
            workspaces: &workspaces,
            visits: &story.visits,
            open: story.current.as_ref(),
            shows_background: story.show_background,
            archived: &archived[..seen.archived],
            shows_all_archived_agents: seen.agents,
            latest_archived: &latest_archived,
            entries: &entries,
            files: &files,
        };
        let list = List::new(view.sections(), &metrics, direction);
        assert_eq!(lines(&list), step.lines, "step {index}: {act:?}");
        let expected = match &*seen.arrives {
            "nothing" => Expected::Nothing,
            "more" => Expected::More,
            "any" => Expected::Any,
            _ => Expected::Others,
        };
        let settled = chooser.show(list, expected);
        let to = settled.scrolls_to.or(to);
        assert_eq!(to, step.scrolls.last().copied(), "step {index}: {act:?}");
        let marked = chooser.marked().map(name);
        assert_eq!(marked, step.marked, "step {index}: {act:?}");
        assert_eq!(chooser.marks_by_pointer(), step.pointer, "step {index}");
        let taken = taken.or(settled.takes).map(|row| name(&row.id()));
        assert_eq!(taken, step.taken, "step {index}: {act:?}");
        taken_count += usize::from(taken.is_some());
    }
    taken_count
}

fn play_all(stories: &str) {
    let stories = stories.lines().enumerate().map(|(index, story)| {
        println!("story {index}");
        play(serde_json::from_str(story).unwrap())
    });
    assert!(stories.sum::<usize>() > 0);
}

#[test]
fn lists_and_marks_what_the_original_does() {
    play_all(include_str!("original-lists.jsonl"));
}

/// `PASEO_COMMAND_CENTERS=<file from record-command-center.mjs> cargo test -p
/// paseo-command-center -- --ignored`
#[test]
#[ignore = "needs a recording"]
fn lists_and_marks_what_the_original_does_in_more_stories() {
    play_all(&std::fs::read_to_string(std::env::var("PASEO_COMMAND_CENTERS").unwrap()).unwrap());
}
