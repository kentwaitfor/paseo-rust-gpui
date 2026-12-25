//! The made-up workspaces and actions that the original showed when its pictures were made, and an
//! app that has the command center over its window.

use std::collections::BTreeMap;
use std::rc::Rc;

use gpui::prelude::*;
use gpui::{Context, Entity, Pixels, Size, Window, px, size};
use jiff::{Timestamp, tz::TimeZone};
use paseo_command_center::{
    self as center, Agent, Archived, Entry, Group, Hit, Look, Rank, Shown, Sublist, SublistName,
    Tab, Task, Workspace, sort,
};
use paseo_command_center_view::{CenterEvent, CenterView, Contents, Glyph, Looks, Waits};
use paseo_protocol::CreationSnapshotWorkspace;
use paseo_shortcuts::{Action, Changes, Platform, Shortcuts};
use paseo_ui::icon::Icon;
use paseo_ui::shell::Shell;
use paseo_workspaces::{HostId, ProjectKey, State, WorkspaceKey};
use paseo_workspaces_view::Picture;
use serde::Deserialize;

/// The other tests of the workspaces use them too.
const PLACES: &str = include_str!("../../../paseo-workspaces-view/tests/original-places.json");

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Made;

impl center::App for Made {
    type Key = WorkspaceKey;
    /// Those without one do not matter here.
    type Action = Option<Action>;
    type Icon = Glyph;
}

impl Looks for Made {
    fn shortcut(action: &Option<Action>) -> Option<Action> {
        *action
    }
}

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

fn contents() -> Contents<Made> {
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
fn find(archive: &[Rc<Workspace<Made>>], typed: &str) -> Vec<Archived<Made>> {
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

/// Its section, its rank, its ID, its title and what else one finds it by.
struct Named(&'static str, i32, &'static str, &'static str, &'static str);

fn entry(named: Named, shown: Shown, icon: Glyph, task: Task<Made>) -> Rc<Entry<Made>> {
    let Named(section, tenths, id, title, keywords) = named;
    let look = Look::Action {
        section: Some(section.into()),
        title: title.into(),
        subtitle: None,
        value: (id == "change-theme").then(|| "Light".into()),
    };
    Rc::new(Entry {
        id: id.into(),
        group: Group {
            rank: Rank::tenths(if section == "Agent" { -5 } else { 0 }),
            name: section.to_lowercase(),
        },
        rank: Rank::tenths(tenths),
        keywords: keywords.split(' ').map(Into::into).collect(),
        shown,
        look,
        icon: Some(icon),
        task,
    })
}

fn sublist(
    name: SublistName,
    title: &str,
    placeholder: &str,
    entries: Vec<Rc<Entry<Made>>>,
) -> Task<Made> {
    Task::Open(Rc::new(Sublist {
        name,
        title: title.into(),
        placeholder: placeholder.into(),
        entries,
    }))
}

/// Those that the original has when no workspace is open.
fn entries() -> Vec<Rc<Entry<Made>>> {
    use Glyph::{Bold, Bolder, Usual};
    use Shown::{Always, WhenTyped};
    let run = |action: Action| Task::Run(Some(action));
    let nothing = || Task::Run(None);
    let themes = sublist(
        SublistName::Themes,
        "Change theme",
        "Search themes...",
        themes(),
    );
    let models = sublist(
        SublistName::Models,
        "Switch model",
        "Search models...",
        vec![],
    );
    let action = |rank, id, title, keywords| Named("Actions", rank, id, title, keywords);
    let add = action(0, "add-project", "Add project", "open project folder");
    let new = action(10, "new-workspace", "New workspace", "worktree branch");
    let recent = "switch-recent-workspace";
    let switch = action(15, recent, "Switch recent workspace", "mru previous");
    let import = action(20, "import-session", "Import session", "terminal");
    let home = action(30, "home", "Home", "start pair device providers");
    let schedules = action(50, "schedules", "Schedules", "schedules");
    let settings = action(60, "settings", "Settings", "preferences config");
    let words = "theme change theme switch theme appearance color";
    let theme = action(65, "change-theme", "Change theme", words);
    let keys = action(70, "keyboard-shortcuts", "Keyboard shortcuts", "keys");
    let words = "group grouping sort sidebar project status";
    let grouping = action(80, "sidebar-grouping", "Group by status", words);
    let sidebar = "toggle-left-sidebar";
    let sidebar = action(80, sidebar, "Toggle left sidebar", "panel workspaces");
    let model = Named("Agent", 10, "switch-model", "Switch model", "select model");
    let mut all = vec![
        entry(
            add,
            WhenTyped,
            Bold(Icon::FolderPlus),
            run(Action::OpenProject),
        ),
        entry(new, Always, Bolder(Icon::Plus), run(Action::NewWorkspace)),
        entry(
            switch,
            WhenTyped,
            Bold(Icon::ArrowLeftRight),
            run(Action::SwitchWorkspace),
        ),
        entry(import, Always, Bold(Icon::Import), nothing()),
        entry(home, WhenTyped, Bold(Icon::House), nothing()),
        entry(schedules, Always, Bold(Icon::CalendarClock), nothing()),
        entry(
            settings,
            Always,
            Bold(Icon::Settings),
            run(Action::ToggleSettings),
        ),
        entry(theme, Always, Usual(Icon::Palette), themes),
        entry(
            keys,
            Always,
            Bold(Icon::Keyboard),
            run(Action::ToggleShortcuts),
        ),
        entry(grouping, WhenTyped, Bold(Icon::CircleDashed), nothing()),
        entry(
            sidebar,
            WhenTyped,
            Bold(Icon::PanelLeft),
            run(Action::ToggleSidebar),
        ),
        entry(model, Always, Usual(Icon::Bot), models),
    ];
    sort(&mut all);
    all
}

fn themes() -> Vec<Rc<Entry<Made>>> {
    let swatches = [
        ("System", None),
        ("Light", Some(0xffffff)),
        ("Dark", Some(0x2d8b62)),
        ("Zinc", Some(0x808080)),
        ("Midnight", Some(0x4a6ba8)),
        ("Claude", Some(0xd97757)),
        ("Ghostty", Some(0x8caaee)),
        ("Nikus", Some(0xe1cd81)),
        ("Pure black", Some(0x000000)),
    ];
    let theme = |(rank, (name, color)): (i32, (&str, Option<u32>))| {
        let icon = color.map_or(Glyph::Usual(Icon::Monitor), Glyph::Swatch);
        Rc::new(Entry {
            id: format!("themes:built-in:{name}"),
            group: Group {
                rank: Rank::from(0),
                name: "themes".into(),
            },
            rank: Rank::from(rank),
            keywords: vec![],
            shown: Shown::Always,
            look: Look::Choice {
                path: vec![name.into()],
                chosen: name == "Light",
            },
            icon: Some(icon),
            task: Task::Run(None),
        })
    };
    (0..).zip(swatches).map(theme).collect()
}

/// The app, and the command center over it.
pub struct App {
    shell: Entity<Shell>,
    pub center: Entity<CenterView<Made>>,
    contents: Contents<Made>,
    /// What the user wanted, but not that something changed.
    pub events: Vec<CenterEvent<Made>>,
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
        change: impl FnOnce(&mut Contents<Made>),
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
