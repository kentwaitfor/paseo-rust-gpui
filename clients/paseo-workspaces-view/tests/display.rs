//! The menu for what the list shows, and how.

#[allow(dead_code, reason = "the other tests use the rest")]
mod sample;

use std::time::Duration;

use gpui::{Entity, PlatformInput, ScrollDelta, ScrollEvent, point, px, size};
use paseo_protocol::{WorkspaceLabelColor, WorkspaceLabelDefinition};
use paseo_ui::driver::Driver;
use paseo_ui::names::{Name, SIDEBAR_DISPLAY};
use paseo_workspaces::{
    Access, Arrange, Catalog, Grouping, HostId, LabelName, Labelled, ProjectKey, RowItem, Show,
    Sort, WorkspaceKey,
};
use paseo_workspaces_view::{ListEvent, names};
use sample::{App, look, started};

struct Display {
    driver: Driver,
    app: Entity<App>,
}

fn workspace(id: &str) -> WorkspaceKey {
    WorkspaceKey {
        host: HostId("srv_parity".into()),
        id: id.into(),
    }
}

fn project(id: &str) -> ProjectKey {
    ProjectKey(format!(r#"["srv_parity","{id}"]"#))
}

impl Display {
    fn open() -> Self {
        let (driver, app) = started(&look("projects"));
        let mut own = Self { driver, app };
        own.open_menu();
        own
    }

    fn open_menu(&mut self) {
        self.driver.click(&SIDEBAR_DISPLAY);
        self.wait();
    }

    fn app<T>(&mut self, act: impl FnOnce(&mut App, &mut gpui::Context<App>) -> T) -> T {
        let app = self.app.clone();
        let done = self.driver.update(|_, cx| app.update(cx, act));
        self.wait();
        done
    }

    fn wait(&mut self) {
        self.driver.wait(Duration::from_secs(1));
    }

    fn click(&mut self, name: &Name) {
        self.driver.hover(name);
        self.wait();
        self.driver.click(name);
        self.wait();
    }

    fn has(&mut self, name: &Name) -> bool {
        self.driver.find(name).is_some()
    }

    fn events(&mut self) -> Vec<ListEvent> {
        self.app(|app, _| std::mem::take(&mut app.events))
    }
}

#[test]
fn a_choice_among_others_closes_the_menu() {
    let mut own = Display::open();
    own.click(&names::DISPLAY_GROUPING);
    own.click(&names::grouping("none"));
    assert_eq!(own.events(), [Arrange::Group(Grouping::None).into()]);
    assert!(!own.has(&names::DISPLAY));

    own.open_menu();
    own.click(&names::DISPLAY_SORT);
    assert!(!own.has(&names::sort("manual")), "only inside projects");
    own.click(&names::sort("statusChange"));
    assert_eq!(own.events(), [Arrange::Sort(Sort::StateChange).into()]);
}

#[test]
fn old_daemons_leave_only_some_orders() {
    let mut own = Display::open();
    own.app(|app, cx| {
        app.has_times = false;
        app.show(cx);
    });
    own.click(&names::DISPLAY_SORT);
    assert!(own.has(&names::sort("manual")));
    assert!(own.has(&names::DISPLAY_OLD_DAEMON));
    assert!(!own.has(&names::sort("created")));
    own.click(&names::DISPLAY_OLD_DAEMON);
    assert_eq!(own.events(), []);
}

#[test]
fn rows_show_what_is_chosen_while_the_menu_stays() {
    let mut own = Display::open();
    own.app(|app, cx| app.keep("w1", cx));
    assert!(own.has(&names::CHANGE_REQUEST));
    assert!(!own.has(&names::PROJECT));
    own.click(&names::DISPLAY_SHOW);
    own.click(&names::row_item("project"));
    own.click(&names::row_item("changeRequest"));
    let wanted = [Show::Item(RowItem::Project), Show::Item(RowItem::Change)];
    assert_eq!(own.events(), wanted.map(ListEvent::from));
    assert!(own.has(&names::PROJECT));
    assert!(!own.has(&names::CHANGE_REQUEST));

    assert!(own.has(&names::TIMESTAMP));
    own.click(&names::trailing("diff"));
    assert!(!own.has(&names::TIMESTAMP));
    own.click(&names::trailing("timestamp"));
    assert!(own.has(&names::TIMESTAMP));
    own.click(&names::trailing("timestamp"));
    assert!(!own.has(&names::TIMESTAMP), "the same again");

    own.click(&names::DISPLAY_CHECKS);
    own.click(&names::checks_display("icon"));
    assert!(!own.has(&names::DISPLAY));
}

#[test]
fn a_filter_hides_the_rest_until_it_is_cleared() {
    let mut own = Display::open();
    let row = |id| names::row(&workspace(id));
    own.app(|app, cx| {
        let label = |name: &str| WorkspaceLabelDefinition {
            name: name.into(),
            color: WorkspaceLabelColor::Red,
        };
        app.labels = Catalog::new(
            &[label("Urgent"), label("Later")],
            Access::Online { has_failed: false },
        );
        app.label("w3", &["urgent"], cx);
    });
    let urgent = LabelName::new("urgent").unwrap().key();
    own.click(&names::DISPLAY_LABELS);
    assert!(!own.has(&names::CLEAR_LABELS));
    own.click(&names::label_filter("Urgent"));
    let wanted = Arrange::Label(Labelled::With(urgent));
    assert_eq!(own.events(), [wanted.into()]);
    assert!(own.has(&row("w3")));
    assert!(!own.has(&row("w8")));
    own.click(&names::CLEAR_LABELS);
    assert_eq!(own.events(), [Arrange::AnyLabel.into()]);
    assert!(own.has(&names::UNLABELLED), "the menu stays");
    own.click(&names::MANAGE_LABELS);
    assert_eq!(own.events(), [ListEvent::ManageLabels]);

    own.open_menu();
    own.click(&names::DISPLAY_PROJECTS);
    own.click(&names::project_choice(&project("empty")));
    let wanted = Arrange::Project(project("empty"));
    assert_eq!(own.events(), [wanted.into()]);
    assert!(!own.has(&row("w3")));
    own.click(&names::ALL_PROJECTS);
    assert!(own.has(&row("w3")));

    own.click(&names::DISPLAY_LABELS);
    own.click(&names::label_filter("Later"));
    own.driver.press("escape escape");
    own.wait();
    own.events();
    own.click(&names::CLEAR_FILTERS);
    assert_eq!(own.events(), [Arrange::Unfiltered.into()]);
    assert!(own.has(&row("w3")));
}

#[test]
fn after_escape_the_button_says_what_it_is() {
    let mut own = Display::open();
    let tooltip = Name::of(SIDEBAR_DISPLAY.as_str(), "tooltip");
    assert!(!own.has(&tooltip));
    own.driver.press("escape");
    own.wait();
    assert!(!own.has(&names::DISPLAY));
    assert!(own.has(&tooltip));

    // Not after the mouse closed it.
    own.open_menu();
    own.driver
        .click_at(gpui::point(gpui::px(600.), gpui::px(500.)));
    own.wait();
    assert!(!own.has(&names::DISPLAY));
    assert!(!own.has(&tooltip));
}

#[test]
fn a_label_that_nobody_has_leaves_only_the_way_back() {
    let mut own = Display::open();
    own.app(|app, cx| {
        let label = WorkspaceLabelDefinition {
            name: "Later".into(),
            color: WorkspaceLabelColor::Red,
        };
        app.labels = Catalog::new(&[label], Access::Online { has_failed: false });
        app.show(cx);
    });
    own.click(&names::DISPLAY_LABELS);
    own.click(&names::label_filter("Later"));
    assert!(own.has(&names::CLEAR_FILTERS));
    assert!(own.has(&names::DISPLAY), "the menu stays");
    assert!(own.has(&SIDEBAR_DISPLAY));
}

#[test]
fn many_projects_scroll_in_a_menu_that_stays_in_the_window() {
    let mut own = Display::open();
    own.app(|app, cx| app.fill(30, cx));
    let last = names::project_choice(&project("many-29"));
    for height in [720., 540.] {
        own.driver.press("escape");
        own.wait();
        own.driver.resize(size(px(1280.), px(height)));
        own.open_menu();
        own.click(&names::DISPLAY_PROJECTS);
        let first = own.driver.find(&names::ALL_PROJECTS).expect("the menu");
        assert!(first.top() >= px(0.));
        let position = first.center() + point(px(0.), px(200.));
        own.driver.move_mouse(position);
        let is_in = |own: &mut Display| {
            let place = own.driver.find(&last);
            place.is_some_and(|place| place.bottom() <= px(height))
        };
        assert!(!is_in(&mut own), "{height}");
        let event = PlatformInput::Scroll(ScrollEvent {
            position,
            delta: ScrollDelta::Pixels(point(px(0.), px(-5000.))),
            ..ScrollEvent::default()
        });
        own.driver.update(|window, cx| {
            window.dispatch_event(event, cx);
        });
        own.wait();
        assert!(is_in(&mut own), "{height}");
    }
}
