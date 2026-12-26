//! Fills in the fields of a new workspace as a person would. The places are those that the original
//! has in a browser for the same project.

use std::cell::RefCell;
use std::rc::Rc;
use std::time::Duration;

use gpui::prelude::*;
use gpui::{App, Bounds, Context, Entity, Pixels, Size, Window, div, px, size};
use jiff::Timestamp;
use jiff::tz::TimeZone;
use paseo_client::references::Found;
use paseo_protocol::{
    BranchSuggestionsResponsePayloadBranchDetailsItem as Detail, CheckoutWorktree,
};
use paseo_ui::driver::Driver;
use paseo_ui::icon::Icon;
use paseo_ui::names::Name;
use paseo_ui::picker::{NOTHING_FOUND, PICKER};
use paseo_ui::theme::Preference;
use paseo_workspaces::ProjectKey;
use paseo_workspaces::new_workspace::{
    Action, Base, BaseId, Bases, Candidate, Choice, Isolation, Kind, Place,
};
use paseo_workspaces_view::new_workspace::{
    BaseField, Daemon, Fields, FieldsEvent, FieldsView, Launches, Link, Way, names,
};
use serde_json::json;

const WIDE: Size<Pixels> = size(px(1000.), px(800.));
const PHONE: Size<Pixels> = size(px(390.), px(844.));
/// The line of a search is so much higher on a Mac than on Linux, where the original was measured.
const MAC: Pixels = px(1.);
const NOW: &str = "2026-01-02T00:00:00Z";

struct Page {
    fields: Entity<FieldsView>,
}

impl Render for Page {
    fn render(&mut self, window: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let is_wide = window.viewport_size().width == WIDE.width;
        let (left, top) = if is_wide { (320., 312.) } else { (0., 380.) };
        let place = div().absolute().left(px(left)).top(px(top)).right_0();
        div().size_full().child(place.child(self.fields.clone()))
    }
}

struct Person {
    driver: Driver,
    fields: Entity<FieldsView>,
    shown: Fields,
    heard: Rc<RefCell<Vec<FieldsEvent>>>,
}

fn project(id: &str) -> Candidate {
    Candidate::untold("host", id, id, &format!("/work/{id}"))
}

fn worktree(branch: &str, created: &str, contains_cwd: bool) -> CheckoutWorktree {
    let told = json!({
        "path": format!("/trees/{branch}"), "branchName": branch, "head": null,
        "createdAt": created, "containsCwd": contains_cwd,
    });
    serde_json::from_value(told).expect("a worktree")
}

fn bases(chosen: &str) -> Bases {
    let detail = |name: &str, date: i64, ahead: i64| -> Detail {
        let told = json!({
            "name": name, "committerDate": date, "hasLocal": true, "hasRemote": ahead > 0,
            "localAhead": ahead, "localBehind": 0,
        });
        serde_json::from_value(told).expect("a branch")
    };
    let details = [
        detail("feature/one", 4, 0),
        detail("main", 3, 2),
        detail("old-work", 2, 0),
    ];
    let change: Found = serde_json::from_value(json!({
        "kind": "change_request", "forge": "github", "number": 12, "title": "Keep empty lines",
        "url": "https://example.com/12", "body": "They were lost.", "state": "merged",
        "projectPath": null, "baseRefName": "main", "headRefName": "lines", "updatedAt": NOW,
    }))
    .expect("a change request");
    let all = Bases::new(&details, std::slice::from_ref(&change), None);
    let chosen = all.get(&BaseId::Branch(chosen.into())).cloned();
    Bases::new(&details, &[change], chosen)
}

fn fields() -> Fields {
    let host = Daemon {
        id: "host".into(),
        label: "parity-host".into(),
        icon: Icon::Server,
        link: Link::Online,
        way: Some(Way {
            icon: Icon::Monitor,
            label: "Local".into(),
            address: None,
        }),
    };
    Fields {
        projects: vec![project("other"), project("repo")],
        choice: Choice::Project(project("repo")),
        has_no_project: true,
        host: "host".into(),
        hosts: vec![host],
        place: Place::Local,
        makes_worktrees: true,
        worktrees: vec![
            worktree("main", "2026-01-01T00:00:00Z", true),
            worktree("old-work", "2026-01-01T00:00:00Z", false),
            worktree("newer", "2026-01-01T23:55:00Z", false),
        ],
        base: None,
        launch: Launches::default(),
        is_locked: false,
    }
}

fn base() -> BaseField {
    BaseField {
        bases: bases("refs/heads/main"),
        for_branch: Action::BranchOff,
        for_change: Action::CheckOut,
        chooses_action: true,
        is_gitlab: false,
        is_loading: false,
        seeks_branches: false,
        seeks_changes: false,
    }
}

impl Person {
    fn new(size: Size<Pixels>, shown: Fields) -> Self {
        let made = Rc::new(RefCell::new(None));
        let heard = Rc::new(RefCell::new(vec![]));
        let (out, events, first) = (made.clone(), heard.clone(), shown.clone());
        let driver = Driver::open(size, Preference::Auto, move |_, cx| {
            let clock = |_: &App| {
                let now: Timestamp = NOW.parse().expect("a time");
                now.to_zoned(TimeZone::UTC)
            };
            let fields = cx.new(|cx| FieldsView::new(first, clock, cx));
            let hear = move |_: &mut Page, _, event: &FieldsEvent, _: &mut Context<Page>| {
                events.borrow_mut().push(event.clone());
            };
            cx.subscribe(&fields, hear).detach();
            out.replace(Some(fields.clone()));
            Page { fields }
        });
        Self {
            driver,
            fields: made.take().expect("it was made"),
            shown,
            heard,
        }
    }

    fn show(&mut self, change: impl FnOnce(&mut Fields)) {
        change(&mut self.shown);
        let (fields, shown) = (self.fields.clone(), self.shown.clone());
        self.driver
            .update(|_, cx| fields.update(cx, |fields, cx| fields.show(shown, cx)));
    }

    /// What it said since the last time.
    fn told(&mut self) -> Vec<FieldsEvent> {
        self.heard.take()
    }

    fn place(&mut self, name: &Name) -> Bounds<Pixels> {
        let found = self.driver.find(name);
        found.unwrap_or_else(|| panic!("{name:?} is missing"))
    }

    fn is_there(&mut self, name: &Name) -> bool {
        self.driver.find(name).is_some()
    }

    /// Of the field or row, as a screen reader says it.
    fn says(&mut self, name: &Name) -> Option<String> {
        self.driver.heard(name)?.label
    }
}

fn key(id: &str) -> ProjectKey {
    project(id).key
}

#[test]
fn each_project_and_none_can_be_chosen() {
    let mut person = Person::new(WIDE, fields());
    assert_eq!(person.place(&names::PROJECT).size.height, px(28.));
    person.driver.click(&names::PROJECT);
    let list = person.place(&PICKER);
    assert_eq!(list.origin, gpui::point(px(336.), px(345.)));
    // The original has one project less.
    assert_eq!(list.size, size(px(360.), px(169. + 36.) + MAC));
    let none = person.place(&names::NO_PROJECT);
    assert_eq!(none.origin, gpui::point(px(337.), px(391.) + MAC));
    let row = person.place(&names::project(&key("other")));
    assert_eq!((row.top(), row.size.height), (px(436.) + MAC, px(36.)));
    person.driver.click(&names::project(&key("other")));
    let done = FieldsEvent::Done;
    let picked = FieldsEvent::Project(key("other"));
    assert_eq!(person.told(), [picked, done.clone()]);

    person.driver.click(&names::PROJECT);
    person.driver.type_text("no pro");
    person.driver.press("enter");
    assert_eq!(person.told(), [FieldsEvent::NoProject, done.clone()]);

    person.driver.click(&names::PROJECT);
    person.driver.click(&names::ADD_PROJECT);
    assert_eq!(person.told(), [FieldsEvent::AddProject, done]);
}

#[test]
fn a_daemon_shows_how_it_is_reached() {
    let mut person = Person::new(WIDE, fields());
    person.driver.click(&names::HOST);
    let list = person.place(&PICKER);
    assert_eq!(list.size, size(px(320.), px(105.)));
    let row = person.place(&names::host("host"));
    assert_eq!((row.top(), row.size.height), (px(350.), px(52.)));
    person.driver.click(&names::ADD_HOST);
    assert_eq!(person.told(), [FieldsEvent::AddHost, FieldsEvent::Done]);
}

#[test]
fn agents_work_in_the_project_or_in_a_worktree() {
    let mut person = Person::new(WIDE, fields());
    assert!(!person.is_there(&names::BASE));
    person.driver.click(&names::PLACE);
    let list = person.place(&PICKER);
    assert_eq!(list.size.height, px(118.));
    person.driver.click(&names::NEW_WORKTREE);
    let done = FieldsEvent::Done;
    let new = FieldsEvent::Isolation(Isolation::Worktree);
    assert_eq!(person.told(), [new, done.clone()]);

    // The newest is the first guess.
    person.driver.click(&names::PLACE);
    person.driver.click(&names::EXISTING_WORKTREE);
    let newer = FieldsEvent::Existing("/trees/newer".into());
    assert_eq!(person.told(), [newer, done.clone()]);

    person.show(|fields| {
        fields.place = Place::Existing("/trees/old-work".into());
        fields.base = Some(base());
    });
    assert!(!person.is_there(&names::BASE));
    person.driver.click(&names::PLACE);
    person.driver.click(&names::EXISTING_WORKTREE);
    let old = FieldsEvent::Existing("/trees/old-work".into());
    assert_eq!(person.told(), [old, done.clone()]);

    person.driver.click(&names::WORKTREE);
    assert_eq!(person.place(&PICKER).size.width, px(360.));
    let newer = person.place(&names::worktree("newer"));
    let old = person.place(&names::worktree("old-work"));
    assert_eq!(newer.top() + px(36.), old.top());
    person.driver.click(&names::worktree("newer"));
    let newer = FieldsEvent::Existing("/trees/newer".into());
    assert_eq!(person.told(), [newer, done]);
}

#[test]
fn a_plain_folder_has_no_worktrees() {
    let mut fields = fields();
    fields.makes_worktrees = false;
    let mut person = Person::new(WIDE, fields);
    assert!(person.is_there(&names::HOST));
    assert!(!person.is_there(&names::PLACE));
}

fn in_worktree() -> Fields {
    Fields {
        place: Place::NewWorktree,
        base: Some(base()),
        ..fields()
    }
}

#[test]
fn a_worktree_starts_from_a_branch_or_a_change_request() {
    let mut person = Person::new(WIDE, in_worktree());
    person.driver.click(&names::BASE);
    assert_eq!(person.told(), [FieldsEvent::Seek(Some(String::new()))]);
    let list = person.place(&PICKER);
    assert_eq!(list.size, size(px(440.), px(400.)));
    let (kinds, actions) = (person.place(&names::KINDS), person.place(&names::ACTIONS));
    assert_eq!(
        kinds.origin,
        list.origin + gpui::point(px(13.), px(50.) + MAC)
    );
    assert_eq!((kinds.size.height, actions.top()), (px(28.), kinds.top()));
    assert_eq!(actions.right() + px(13.), list.right());
    let first = person.place(&names::branch("feature/one"));
    assert_eq!(first.top(), list.top() + px(91.) + MAC);
    // Each side of a branch that differs.
    assert!(person.is_there(&names::branch("main")));
    let local = person.says(&names::branch("main (local)"));
    let ahead = "main, local branch, 2 commits ahead of origin main";
    assert_eq!(local.as_deref(), Some(ahead));

    person.driver.click(&names::CHECK_OUT);
    let action = FieldsEvent::Action(Kind::Branch, Action::CheckOut);
    assert_eq!(person.told(), [action]);
    person.show(|fields| fields.base.as_mut().unwrap().for_branch = Action::CheckOut);
    assert!(!person.is_there(&names::branch("main (local)")));

    person.driver.click(&names::CHANGES);
    assert!(!person.is_there(&names::branch("main")));
    let change = person.says(&names::change(12));
    assert_eq!(change.as_deref(), Some("#12 Keep empty lines"));
    person.driver.click(&names::change(12));
    let base = bases("").get(&BaseId::Change(12)).cloned().unwrap();
    let picked = FieldsEvent::Base(Box::new(base));
    assert_eq!(
        person.told(),
        [picked, FieldsEvent::Seek(None), FieldsEvent::Done]
    );
}

#[test]
fn the_daemon_is_asked_once_somebody_stops_typing() {
    let mut person = Person::new(WIDE, in_worktree());
    person.driver.click(&names::BASE);
    person.told();
    person.driver.type_text("fe");
    person.driver.wait(Duration::from_millis(100));
    person.driver.type_text("a");
    person.driver.wait(Duration::from_millis(170));
    assert_eq!(person.told(), []);
    person.driver.wait(Duration::from_millis(20));
    assert_eq!(person.told(), [FieldsEvent::Seek(Some("fea".into()))]);
    // Meanwhile, what is known already is searched.
    assert!(person.is_there(&names::branch("feature/one")));
    assert!(!person.is_there(&names::branch("old-work")));
}

#[test]
fn branches_wait_for_the_first_answer() {
    let mut fields = in_worktree();
    let own = fields.base.as_mut().unwrap();
    (own.is_loading, own.seeks_branches) = (true, true);
    let mut person = Person::new(WIDE, fields);
    person.driver.click(&names::BASE);
    assert!(person.is_there(&NOTHING_FOUND));
    person.show(|fields| fields.base.as_mut().unwrap().is_loading = false);
    assert!(person.is_there(&names::branch("main")));
}

#[test]
fn the_list_of_bases_keeps_its_place_and_stays_in_a_low_window() {
    let mut fields = in_worktree();
    let own = fields.base.as_mut().unwrap();
    (own.is_loading, own.seeks_branches) = (true, true);
    let mut person = Person::new(WIDE, fields);
    person.driver.click(&names::BASE);
    person.driver.wait(Duration::from_millis(300));
    let place = person.driver.find(&PICKER).expect("it is open");
    person.show(|fields| {
        let own = fields.base.as_mut().unwrap();
        (own.is_loading, own.seeks_branches) = (false, false);
    });
    assert_eq!(person.driver.find(&PICKER), Some(place));
    person.driver.click(&names::CHANGES);
    assert_eq!(person.driver.find(&PICKER), Some(place));

    person.driver.press("escape");
    person.driver.wait(Duration::from_millis(300));
    person.driver.resize(size(WIDE.width, px(500.)));
    person.driver.click(&names::BASE);
    person.driver.wait(Duration::from_millis(300));
    let place = person.driver.find(&PICKER).expect("it is open");
    assert!(place.top() >= px(0.) && place.bottom() <= px(500.));
}

#[test]
fn it_opens_with_the_list_of_what_is_chosen() {
    let mut fields = in_worktree();
    let own = fields.base.as_mut().unwrap();
    let change = own.bases.get(&BaseId::Change(12)).cloned();
    assert!(matches!(change, Some(Base::Change(_))));
    own.bases = Bases::new(&[], &[], change);
    own.chooses_action = false;
    let mut person = Person::new(WIDE, fields);
    person.driver.click(&names::BASE);
    assert!(person.is_there(&names::change(12)));
    assert!(!person.is_there(&names::ACTIONS));
}

#[test]
fn nothing_changes_while_the_workspace_is_on_its_way() {
    let mut fields = in_worktree();
    fields.is_locked = true;
    let mut person = Person::new(WIDE, fields);
    for field in [names::PROJECT, names::HOST, names::PLACE, names::BASE] {
        person.driver.click(&field);
        assert!(!person.is_there(&PICKER), "{field:?}");
    }
    let fields = person.fields.clone();
    person.driver.update(|window, cx| {
        fields.update(cx, |fields, cx| fields.choose_project(window, cx));
    });
    assert!(!person.is_there(&PICKER));
    assert_eq!(person.told(), []);
}

#[test]
fn on_a_phone_the_fields_are_below_each_other() {
    let mut person = Person::new(PHONE, fields());
    for (name, top) in [
        (names::PROJECT, 380.),
        (names::HOST, 444.),
        (names::PLACE, 508.),
    ] {
        let place = person.place(&name);
        assert_eq!(place.origin, gpui::point(px(16.), px(top)));
        assert_eq!(place.size, size(px(358.), px(56.)));
    }
    let before = person.place(&names::FIELDS);
    person.show(|fields| {
        fields.place = Place::NewWorktree;
        fields.base = Some(base());
    });
    assert_eq!(person.place(&names::BASE).top(), px(572.));
    assert_eq!(person.place(&names::FIELDS), before);
    person.driver.click(&names::BASE);
    person.driver.wait(Duration::from_secs(1));
    assert_eq!(person.place(&names::KINDS).size.height, px(32.));
}
