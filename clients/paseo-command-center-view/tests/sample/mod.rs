//! The made-up workspaces and actions that the original showed when its pictures were made, and an
//! app that has the command center over its window.

use std::collections::BTreeMap;
use std::rc::Rc;

use gpui::prelude::*;
use gpui::{Context, Entity, Pixels, Size, Window, px, size};
use jiff::{Timestamp, tz::TimeZone};
use paseo_command_center::{Agent, Archived, Entry, Hit, Tab, Workspace, sort};
use paseo_command_center_entries::{Paseo, Root, agent, root};
use paseo_command_center_view::{CenterEvent, CenterView, Contents, Waits};
use paseo_composer::controls::Controls;
use paseo_composer::models::{Models, Offer, Provider, Row};
use paseo_protocol::CreationSnapshotWorkspace;
use paseo_settings::ThemeChoice;
use paseo_shortcuts::{Changes, Platform, Shortcuts};
use paseo_ui::shell::Shell;
use paseo_workspaces::{Grouping, HostId, ProjectKey, State, WorkspaceKey};
use paseo_workspaces_view::Picture;
use serde::Deserialize;

/// The other tests of the workspaces use them too.
const PLACES: &str = include_str!("../../../paseo-workspaces-view/tests/original-places.json");

#[derive(Deserialize)]
struct Places {
    /// In milliseconds since 1970.
    now: i64,
    workspaces: Vec<CreationSnapshotWorkspace>,
}

/// What `clients/compare/command-center-pictures.ts` shows in the original.
#[derive(Deserialize)]
pub struct Shows {
    /// By workspace.
    branches: BTreeMap<String, String>,
    archived: Vec<InArchive>,
    pub looks: Vec<Looked>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct InArchive {
    workspace_id: String,
    project_id: Option<String>,
    project_name: Option<String>,
    name: String,
    branch: Option<String>,
    archived_at: String,
    agents: Vec<AgentInArchive>,
}

#[derive(Deserialize)]
struct AgentInArchive {
    id: String,
    title: String,
    provider: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum On {
    /// Paseo's website.
    Browser,
    /// Paseo's app for phones.
    App,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Looked {
    pub name: String,
    /// On a phone if there is something here.
    pub on: Option<On>,
    tab: Option<String>,
    typed: Option<String>,
    #[serde(default)]
    enter: bool,
    #[serde(default)]
    is_landing: bool,
}

pub fn shows() -> Shows {
    serde_json::from_str(include_str!("../looks.json")).expect("the looks")
}

pub fn workspace(id: &str) -> WorkspaceKey {
    WorkspaceKey {
        host: HostId("srv_parity".into()),
        id: id.into(),
    }
}

/// In milliseconds since 1970.
fn time(written: &str) -> i64 {
    let time: Timestamp = written.parse().expect("a time");
    time.as_millisecond()
}

fn joined(parts: [Option<&str>; 2]) -> String {
    let parts: Vec<_> = parts.into_iter().flatten().collect();
    parts.join(" · ")
}

fn picture(project: Option<(&str, &str)>, state: Option<State>) -> Picture {
    // As the list of workspaces names one that is on this daemon only.
    let key = |id| ProjectKey(format!("[\"srv_parity\",\"{id}\"]"));
    let project = project.map(|(id, name)| (key(id), name.to_owned().into()));
    Picture { project, state }
}

fn contents() -> Contents<Paseo> {
    let places: Places = serde_json::from_str(PLACES).expect("a measurement");
    let shows = shows();
    let mut made = Contents {
        entries: entries(),
        ..Contents::default()
    };
    let there = places.workspaces.iter();
    for own in there.filter(|own| own.archiving_at.as_ref().is_none_or(Option::is_none)) {
        let key = workspace(&own.id);
        let project = match own.project_id.as_deref() {
            Some("alpha") => Some(("alpha", "owner/alpha")),
            other => other.map(|id| (id, id)),
        };
        let state = State::from(&own.status);
        made.pictures
            .insert(key.clone(), picture(project, Some(state)));
        let since = own.status_entered_at.as_ref().and_then(Option::as_ref);
        let since = since.map(|since| time(since));
        let branch = shows.branches.get(&own.id).map(String::as_str);
        made.workspaces.push(Rc::new(Workspace {
            key,
            title: own.name.clone(),
            subtitle: joined([project.map(|project| project.1), branch]),
            change_request: None,
            active_at: since,
            agents: vec![],
            background: false,
        }));
    }
    for own in &shows.archived {
        let key = workspace(&own.workspace_id);
        let project = own.project_id.as_deref().zip(own.project_name.as_deref());
        made.pictures.insert(key.clone(), picture(project, None));
        let agents = own.agents.iter().map(|agent| {
            Rc::new(Agent {
                id: agent.id.clone(),
                title: agent.title.clone(),
                provider: agent.provider.clone(),
            })
        });
        made.latest_archived.push(Rc::new(Workspace {
            key,
            title: own.name.clone(),
            subtitle: joined([project.map(|project| project.1), own.branch.as_deref()]),
            change_request: None,
            active_at: Some(time(&own.archived_at)),
            agents: agents.collect(),
            background: false,
        }));
    }
    made
}

/// What a daemon would answer, for one plain word.
fn find(archive: &[Rc<Workspace<Paseo>>], typed: &str) -> Vec<Archived<Paseo>> {
    let has = |text: &str| text.to_lowercase().contains(typed);
    let found = archive.iter().filter_map(|own| {
        let through = own.agents.iter().find(|agent| has(&agent.title));
        let is_there = has(&own.title) || has(&own.subtitle);
        (is_there || through.is_some()).then(|| {
            Archived::Workspace(Hit {
                workspace: own.clone(),
                through: through.filter(|_| !is_there).cloned(),
            })
        })
    });
    found.collect()
}

/// Those that the original has when no workspace is open, and no model is chosen.
fn entries() -> Vec<Rc<Entry<Paseo>>> {
    let mut entries = root(Root {
        theme: ThemeChoice::Light,
        grouping: Grouping::Project,
        has_keyboard: true,
    });
    let model = Row {
        provider: "claude".into(),
        provider_label: "Claude".into(),
        model: "fast".into(),
        label: "Fast".into(),
        description: None,
        is_older: false,
    };
    entries.extend(agent(&Controls {
        models: Offer {
            providers: vec![Provider {
                id: "claude".into(),
                label: "Claude".into(),
                models: Models::Ready(vec![model]),
                picked: vec![],
            }],
            ..Offer::default()
        },
        ..Controls::default()
    }));
    sort(&mut entries);
    entries
}

/// The app, and the command center over it.
pub struct App {
    shell: Entity<Shell>,
    pub center: Entity<CenterView<Paseo>>,
    contents: Contents<Paseo>,
    /// What the user wanted, but not that something changed.
    pub events: Vec<CenterEvent<Paseo>>,
}

impl App {
    pub fn new(
        on: Option<On>,
        platform: Platform,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let places: Places = serde_json::from_str(PLACES).expect("a measurement");
        let start = cx.background_executor().now();
        let clock = move |cx: &gpui::App| {
            let since = cx.background_executor().now() - start;
            let time = Timestamp::from_millisecond(places.now).expect("a time") + since;
            time.to_zoned(TimeZone::UTC)
        };
        let shortcuts = cx.new(|_| Shortcuts::new(Changes::default()));
        let center = cx.new(|cx| {
            let center = CenterView::new(shortcuts, platform, clock, window, cx);
            match on {
                Some(On::App) => center.fill_phones(),
                _ => center,
            }
        });
        cx.subscribe_in(&center, window, |app, _, event, window, cx| match event {
            CenterEvent::Changed => app.show(window, cx),
            other => app.events.push(other.clone()),
        })
        .detach();
        let shell = cx.new(|cx| {
            let mut shell = Shell::new(window, cx);
            shell.switch_with(center.clone().into(), cx);
            shell.start(cx);
            shell
        });
        Self {
            shell,
            center,
            contents: contents(),
            events: vec![],
        }
    }

    /// Changes what there is.
    pub fn change(
        &mut self,
        change: impl FnOnce(&mut Contents<Paseo>),
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        change(&mut self.contents);
        self.show(window, cx);
    }

    fn show(&self, window: &mut Window, cx: &mut Context<Self>) {
        self.center.update(cx, |center, cx| {
            let mut contents = self.contents.clone();
            let archive = if contents.waits.archive {
                &[][..]
            } else {
                &*contents.latest_archived
            };
            contents.archived = find(archive, center.typed().unwrap_or_default());
            center.show(contents, window, cx);
        });
    }

    /// Does what the script did in the original.
    pub fn look(&mut self, look: &Looked, window: &mut Window, cx: &mut Context<Self>) {
        let tab = match look.tab.as_deref() {
            None => Tab::All,
            Some("workspaces") => Tab::Workspaces,
            Some("archived") => Tab::Archived,
            Some("actions") => Tab::Actions,
            Some(other) => panic!("no tab {other}"),
        };
        if look.is_landing {
            self.contents.waits = Waits {
                archive: true,
                archive_is_new: true,
                ..Waits::default()
            };
        }
        self.center
            .update(cx, |center, cx| center.show_tab(tab, window, cx));
        self.show(window, cx);
    }
}

impl Looked {
    pub fn size(&self) -> Size<Pixels> {
        match self.on {
            Some(_) => size(px(390.), px(844.)),
            None => size(px(1200.), px(800.)),
        }
    }

    /// The keys that were pressed after it was opened, as in `p i n`.
    pub fn keys(&self) -> String {
        let typed = self.typed.as_deref().unwrap_or_default().chars();
        let typed = typed.map(|letter| match letter {
            ' ' => "space".into(),
            other => other.to_string(),
        });
        let enter = self.enter.then(|| "enter".into());
        typed.chain(enter).collect::<Vec<_>>().join(" ")
    }
}

impl Render for App {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        self.shell.clone()
    }
}
