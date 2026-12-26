//! The made-up workspaces that the original showed when it was measured, and an app around the list.

#[allow(dead_code, reason = "only some use it")]
pub mod switched;

use std::cell::RefCell;
use std::collections::BTreeSet;
use std::rc::Rc;
use std::time::Duration;

use gpui::prelude::*;
use gpui::{Context, Entity, Pixels, Size, Window, px, size};
use jiff::{Timestamp, Zoned, tz::TimeZone};
use paseo_protocol::{CreationSnapshotWorkspace, WorkspaceProjectDescriptorPayload};
use paseo_ui::driver::Driver;
use paseo_ui::names::{MENU_BUTTON, Name};
use paseo_ui::pointer::Pointer;
use paseo_ui::shell::Shell;
use paseo_ui::theme::Preference;
use paseo_ui::window_buttons::WindowButtons;
use paseo_workspaces::{
    Abilities, Activities, Arrangement, Catalog, Grouping, Host, HostId, List, Shown, Told,
    WorkspaceKey, list,
};
use paseo_workspaces_view::{Display, ListEvent, ListView};
use serde::Deserialize;
use serde_json::{Map, Value};

/// What `clients/compare/measure-workspaces.mjs` wrote.
#[derive(Deserialize)]
pub struct Measured {
    /// In milliseconds since 1970.
    pub now: i64,
    pub projects: Vec<WorkspaceProjectDescriptorPayload>,
    pub workspaces: Vec<CreationSnapshotWorkspace>,
    pub looks: Vec<Look>,
}

#[derive(Deserialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct Look {
    pub name: String,
    pub size: [f32; 2],
    /// What was pressed, one after the other.
    pub press: Vec<String>,
    /// Where the mouse is then.
    pub hover: Option<String>,
    pub grouping: String,
    pub is_empty: bool,
    /// It is wide, but a finger is the main way to point there.
    #[serde(default)]
    pub is_touch: bool,
    /// From the name of an element to its x, y, width and height.
    pub places: Map<String, Value>,
}

impl Look {
    pub fn size(&self) -> Size<Pixels> {
        size(px(self.size[0]), px(self.size[1]))
    }

    pub fn is_phone(&self) -> bool {
        self.size[0] < 500.
    }
}

/// The look with this name.
pub fn look(name: &str) -> Look {
    let mut looks = measured().looks.into_iter();
    looks.find(|look| look.name == name).expect(name)
}

pub fn measured() -> Measured {
    serde_json::from_str(include_str!("../original-places.json")).expect("a measurement")
}

/// The original's test ID.
pub fn named(id: &str) -> Name {
    let (kind, rest) = id.split_once('-').expect("a longer name");
    Name::of(kind, rest)
}

/// Does with the list what the app does.
pub struct App {
    measured: Measured,
    pub arrangement: Arrangement,
    pub shown: Shown,
    /// The daemon can tell when a workspace was made and last used.
    pub has_times: bool,
    selected: Option<WorkspaceKey>,
    is_empty: bool,
    pub view: Entity<ListView>,
    /// What the user wanted.
    pub events: Vec<ListEvent>,
    pub labels: Catalog,
    pub archiving: BTreeSet<String>,
    pub removing: BTreeSet<String>,
    pub is_near: bool,
}

impl App {
    pub fn list(&mut self) -> List {
        let id = HostId("srv_parity".into());
        let measured = &self.measured;
        let told = match self.is_empty {
            true => Told {
                projects: vec![],
                workspaces: vec![],
            },
            false => Told {
                projects: measured.projects.iter().collect(),
                workspaces: measured.workspaces.iter().collect(),
            },
        };
        let host = Host {
            id: &id,
            name: "parity-host",
            told: Some(told),
            activities: &Activities::default(),
            is_connected: true,
            has_times: self.has_times,
            adds_workspaces: true,
            adds_loose_workspaces: true,
            can: Abilities {
                pins: true,
                marks_unread: true,
                archives: true,
                tells_losses: true,
                removes_projects: true,
                opens_folders: self.is_near,
            },
            labels: &self.labels,
            archiving: &self.archiving,
            removing: &self.removing,
        };
        list(&[host], &mut self.arrangement, self.selected.as_ref())
    }

    fn hear(&mut self, event: &ListEvent, cx: &mut Context<Self>) {
        self.events.push(event.clone());
        match event {
            ListEvent::Open(key) => self.selected = Some(key.clone()),
            ListEvent::Fold(fold) => self.arrangement.toggle(fold.clone()),
            ListEvent::ShowWhole(fold) => self.arrangement.toggle_whole(fold.clone()),
            ListEvent::Arrange(choice) => self.arrangement.apply(choice),
            ListEvent::Reorder(new) => self.arrangement.reorder(new.clone()),
            ListEvent::Show(choice) => self.shown.apply(*choice),
            _ => return,
        }
        self.show(cx);
    }

    /// As if there were no others.
    pub fn keep(&mut self, id: &str, cx: &mut Context<Self>) {
        self.measured.workspaces.retain(|own| own.id == id);
        self.show(cx);
    }

    /// Copies of a project, each with a workspace, until there are so many.
    pub fn fill(&mut self, count: usize, cx: &mut Context<Self>) {
        let told = &mut self.measured;
        for number in told.projects.len()..count {
            let id = format!("many-{number}");
            let mut project = told.projects[0].clone();
            project.project_id.clone_from(&id);
            project.project_display_name.clone_from(&id);
            let mut own = told.workspaces[0].clone();
            (own.id, own.project_id) = (id.clone(), Some(id));
            own.pinned_at = None;
            told.projects.push(project);
            told.workspaces.push(own);
        }
        self.show(cx);
    }

    /// The daemon tells that somebody gave a workspace this title.
    pub fn entitle(&mut self, id: &str, title: &str, cx: &mut Context<Self>) {
        let mut all = self.measured.workspaces.iter_mut();
        let own = all.find(|own| own.id == id).expect(id);
        own.name = title.into();
        own.title = Some(Some(title.into()));
        self.show(cx);
    }

    /// The daemon tells that a workspace has these labels.
    pub fn label(&mut self, id: &str, names: &[&str], cx: &mut Context<Self>) {
        let mut all = self.measured.workspaces.iter_mut();
        let own = all.find(|own| own.id == id).expect(id);
        own.labels = Some(names.iter().map(|name| (*name).to_owned()).collect());
        self.show(cx);
    }

    pub fn show(&mut self, cx: &mut Context<Self>) {
        let (list, selected) = (self.list(), self.selected.clone());
        self.view.update(cx, |view, cx| {
            view.show_labels(&self.labels, cx);
            view.show_display(Display::new(&self.arrangement, &self.shown), cx);
            view.show(list, selected, cx);
        });
    }
}

/// Does something with the only daemon.
pub fn with_host<R>(
    (projects, workspaces): (
        &[WorkspaceProjectDescriptorPayload],
        &[CreationSnapshotWorkspace],
    ),
    act: impl FnOnce(Host<'_>) -> R,
) -> R {
    act(Host {
        id: &HostId("srv_parity".into()),
        name: "parity-host",
        labels: &Catalog::default(),
        archiving: &BTreeSet::new(),
        removing: &BTreeSet::new(),
        told: Some(Told {
            projects: projects.iter().collect(),
            workspaces: workspaces.iter().collect(),
        }),
        activities: &Activities::default(),
        is_connected: true,
        has_times: true,
        adds_workspaces: true,
        adds_loose_workspaces: true,
        can: Abilities::default(),
    })
}

/// It starts at `now`, in milliseconds since 1970, and goes on with the time of the app.
pub fn clock(now: i64, cx: &gpui::App) -> impl Fn(&gpui::App) -> Zoned + 'static {
    let start = cx.background_executor().now();
    move |cx| {
        let since = cx.background_executor().now() - start;
        let time = Timestamp::from_millisecond(now).expect("a time") + since;
        time.to_zoned(TimeZone::UTC)
    }
}

/// The app opens in a window of its own, so it is handed out here.
pub type Handle = Rc<RefCell<Option<Entity<App>>>>;

/// Opens it as in a browser, where the original was measured. On a phone, it opens the sidebar.
pub fn started(look: &Look) -> (Driver, Entity<App>) {
    let handle = Handle::default();
    let open = shell(look, handle.clone());
    let mut driver = Driver::open(look.size(), Preference::Auto, |window, cx| {
        let mut shell = open(window, cx);
        shell.set_window_buttons(WindowButtons::Outside, cx);
        shell
    });
    if look.is_phone() {
        driver.click(&MENU_BUTTON);
        driver.wait(Duration::from_secs(1));
    }
    let app = handle.take().expect("it was opened");
    (driver, app)
}

/// The window of the app, with the list in its sidebar as it was before anything was pressed.
pub fn shell(
    look: &Look,
    handle: Handle,
) -> impl FnOnce(&mut Window, &mut Context<Shell>) -> Shell {
    let look = look.clone();
    move |window, cx| {
        if look.is_touch {
            cx.set_global(Pointer::Finger);
        }
        let measured = measured();
        let mut arrangement = Arrangement::default();
        arrangement.group_by(match &*look.grouping {
            "project" => Grouping::Project,
            "status" => Grouping::State,
            _ => Grouping::None,
        });
        let clock = clock(measured.now, cx);
        let top = Shell::top_of_list(cx);
        let app = cx.new(|cx| {
            let nothing = list(&[], &mut Arrangement::default(), None);
            let view = cx.new(|cx| ListView::new(top, nothing, clock, window, cx));
            cx.subscribe(&view, |app: &mut App, _, event, cx| app.hear(event, cx))
                .detach();
            let mut app = App {
                measured,
                arrangement,
                shown: Shown::default(),
                has_times: true,
                selected: None,
                labels: Catalog::default(),
                archiving: BTreeSet::new(),
                removing: BTreeSet::new(),
                is_near: false,
                is_empty: look.is_empty,
                view,
                events: vec![],
            };
            app.show(cx);
            app
        });
        let mut shell = Shell::new(window, cx);
        shell.list_workspaces(app.read(cx).view.clone().into(), cx);
        shell.start(cx);
        handle.replace(Some(app));
        shell
    }
}
