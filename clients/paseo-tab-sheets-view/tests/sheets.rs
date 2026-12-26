//! Uses the sheets over a chat as a person with a phone would. What closes them and where they are
//! is as in Paseo's `compact-workspace-sheet.spec.ts`.

use std::cell::RefCell;
use std::rc::Rc;
use std::time::Duration;

use gpui::prelude::*;
use gpui::{AnyView, Context, Entity, Pixels, Size, Window, div, px, size};
use jiff::Zoned;
use jiff::tz::TimeZone;
use paseo_client::subagents::{Shown as Subagents, Subagent};
use paseo_tab_sheets_view::names::{self, sheet};
use paseo_tab_sheets_view::{
    Mark, PaneEvent, PaneHeader, SheetPane, Shown, TabSheets, TabSheetsEvent,
};
use paseo_ui::driver::Driver;
use paseo_ui::file_actions::{OpenFileAction, OpenFileOffers};
use paseo_ui::icon::Icon;
use paseo_ui::names::{Name, Named, SHEET_HANDLE};
use paseo_ui::theme::Preference;
use paseo_workspaces::subagents::{Child, Parent as Of, rows};
use paseo_workspaces::{HostId, Subject, Tabs, WorkspaceKey};
use paseo_workspaces_view::names::{SUBAGENT, SUBAGENTS};
use paseo_workspaces_view::{PageClosed, Track, TrackEvent, TrackRow, TrackView};
use serde_json::json;

const PHONE: Size<Pixels> = size(px(390.), px(844.));
const BACKDROP: Name = Name::new("sheet-backdrop");
const LINE: Name = Name::new("line");

/// Longer than any window.
struct Lines;

impl Render for Lines {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
            .named(Name::new("lines"))
            .size_full()
            .overflow_y_scroll()
            .child(div().named(LINE).h(px(3000.)).w_full())
    }
}

struct Page<V>(Entity<V>);

impl<V: Render> Render for Page<V> {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div().size_full().relative().child(self.0.clone())
    }
}

struct Person {
    driver: Driver,
    sheets: Entity<TabSheets>,
    heard: Rc<RefCell<Vec<TabSheetsEvent>>>,
}

fn subject(id: &str) -> Subject {
    Subject::File(id.into())
}

fn file(name: &'static str) -> PaneHeader {
    PaneHeader {
        mark: Mark::File(name.into()),
        title: name.into(),
        may_be_tab: false,
        file: Some(OpenFileOffers {
            shows_in_tree: true,
            downloads: true,
            has_relative_path: true,
            ..OpenFileOffers::default()
        }),
    }
}

fn agent(title: &'static str) -> PaneHeader {
    PaneHeader {
        mark: Mark::Icon(Icon::Bot),
        title: title.into(),
        may_be_tab: true,
        file: None,
    }
}

impl Person {
    fn new() -> Self {
        let made = Rc::new(RefCell::new(None));
        let heard = Rc::<RefCell<Vec<_>>>::default();
        let (out, events) = (made.clone(), Rc::clone(&heard));
        let driver = Driver::open(PHONE, Preference::Auto, move |_, cx| {
            let sheets = cx.new(|_| TabSheets::new());
            cx.subscribe(&sheets, move |_: &mut Page<_>, _, event, _| {
                events.borrow_mut().push(TabSheetsEvent::clone(event));
            })
            .detach();
            out.replace(Some(sheets.clone()));
            Page(sheets)
        });
        let sheets = made.take().expect("it was made");
        Self {
            driver,
            sheets,
            heard,
        }
    }

    /// Shows these, and waits until they are where they stay.
    fn show(&mut self, sheets: &[(&'static str, PaneHeader)]) {
        let all = self.sheets.clone();
        self.driver.update(|window, cx| {
            let shown = |(id, header): &(&'static str, PaneHeader)| Shown {
                subject: subject(id),
                header: header.clone(),
                content: cx.new(|_| Lines).into(),
            };
            let shown = sheets.iter().map(shown).collect();
            all.update(cx, |all, cx| all.show(shown, window, cx));
        });
        self.rest();
    }

    fn stay(&mut self, id: &str) {
        let subject = subject(id);
        let all = self.sheets.clone();
        self.driver
            .update(|window, cx| all.update(cx, |all, cx| all.stay(&subject, window, cx)));
        self.rest();
    }

    fn rest(&mut self) {
        self.driver.wait(Duration::from_secs(1));
    }

    /// Its upper side and its height, if it is there.
    fn place(&mut self, id: &str) -> Option<(f32, f32)> {
        let place = self.driver.find(&sheet(&subject(id)))?;
        Some((place.top().into(), place.size.height.into()))
    }

    fn heard(&self) -> Vec<TabSheetsEvent> {
        self.heard.take()
    }
}

#[test]
fn it_covers_almost_all_of_the_window() {
    let mut person = Person::new();
    person.show(&[("a", file("linked.ts"))]);
    let (top, height) = person.place("a").expect("it is there");
    assert!((top - 844. * 0.08).abs() < 1., "{top}");
    assert!((height - 844. * 0.92).abs() < 1., "{height}");
    let header = person.driver.find(&names::HEADER).expect("a header");
    assert_eq!(header.size.height, px(65.));
    let body = person.driver.find(&names::BODY).expect("a body");
    assert!((f32::from(body.bottom()) - 844.).abs() < 1.);
}

#[test]
fn it_moves_only_by_its_grip_and_its_header() {
    for held in [SHEET_HANDLE, names::HEADER] {
        let mut person = Person::new();
        person.show(&[("a", agent("A"))]);
        let at_rest = person.place("a");
        // What is below scrolls.
        person.driver.drag_down(&names::BODY, 300);
        person.rest();
        assert_eq!(person.place("a"), at_rest);
        assert!(person.heard().is_empty());
        person.driver.drag_down(&held, 40);
        person.rest();
        assert_eq!(person.place("a"), at_rest, "a little is not enough");
        person.driver.drag_down(&held, 600);
        person.rest();
        assert_eq!(person.place("a"), None);
        assert_eq!(person.heard(), [TabSheetsEvent::Close(subject("a"))]);
    }
}

#[test]
fn every_way_to_close_it_asks_its_owner_once() {
    for button in [names::CLOSE, BACKDROP] {
        let mut person = Person::new();
        person.show(&[("a", file("linked.ts"))]);
        let at_rest = person.place("a");
        for _ in 0..2 {
            if button == BACKDROP {
                person.driver.click_at(gpui::point(px(200.), px(20.)));
            } else {
                person.driver.click(&button);
            }
            person.rest();
            assert_eq!(person.place("a"), None);
            assert_eq!(person.heard(), [TabSheetsEvent::Close(subject("a"))]);
            // There are changes that are not saved, and the user wants to keep them.
            person.stay("a");
            assert_eq!(person.place("a"), at_rest);
        }
        person.show(&[]);
        assert_eq!(person.place("a"), None);
        assert!(person.heard().is_empty(), "the user did not close it");
        person.stay("a");
        assert_eq!(person.place("a"), None, "it is gone for good");
    }
}

#[test]
fn a_new_one_comes_over_the_others() {
    let mut person = Person::new();
    person.show(&[("a", agent("A"))]);
    person.show(&[("a", agent("A")), ("b", file("b.rs"))]);
    assert!(person.place("a").is_some());
    // Only the upper one hears it.
    person.driver.click(&names::CLOSE);
    person.rest();
    assert_eq!(person.heard(), [TabSheetsEvent::Close(subject("b"))]);
    person.show(&[("a", agent("A"))]);
    assert_eq!(person.place("b"), None);
    person.driver.click(&names::OPEN_AS_TAB);
    assert_eq!(person.heard(), [TabSheetsEvent::OpenAsTab(subject("a"))]);
    // Now it is a tab.
    person.show(&[]);
    assert_eq!(person.place("a"), None);
    assert!(person.heard().is_empty());
    // It can come again.
    person.show(&[("a", agent("A"))]);
    assert!(person.place("a").is_some());
}

#[test]
fn a_file_has_a_menu() {
    let mut person = Person::new();
    person.show(&[("a", file("linked.ts"))]);
    assert!(person.driver.find(&names::OPEN_AS_TAB).is_none());
    let item = |name| Name::of(names::FILE_MENU.as_str(), name);
    person.driver.click(&names::FILE_MENU_BUTTON);
    person.rest();
    let mut last = px(0.);
    for name in [
        "reveal-in-files",
        "download",
        "copy-path",
        "copy-relative-path",
    ] {
        let place = person.driver.find(&item(name)).expect("an item");
        assert!(place.top() >= last && place.bottom() <= px(844.), "{name}");
        last = place.bottom();
    }
    assert!(person.driver.find(&item("open-in-default-app")).is_none());
    person.driver.click(&item("copy-path"));
    person.rest();
    let chosen = |action| TabSheetsEvent::File(subject("a"), action);
    assert_eq!(person.heard(), [chosen(OpenFileAction::CopyPath)]);
    assert!(person.place("a").is_some());
    // The sheet covers the tree.
    person.driver.click(&names::FILE_MENU_BUTTON);
    person.rest();
    person.driver.click(&item("reveal-in-files"));
    person.rest();
    assert_eq!(
        person.heard(),
        [
            chosen(OpenFileAction::ShowInTree),
            TabSheetsEvent::Close(subject("a"))
        ]
    );
    assert_eq!(person.place("a"), None);
}

#[test]
fn a_wide_window_has_none() {
    let mut person = Person::new();
    person.show(&[("a", agent("A"))]);
    person.driver.resize(size(px(1200.), px(800.)));
    assert_eq!(person.place("a"), None);
    person.show(&[]);
    person.driver.resize(PHONE);
    person.rest();
    assert_eq!(person.place("a"), None);
}

#[test]
fn it_shows_what_the_rules_say() {
    let mut person = Person::new();
    let mut tabs = Tabs::new(WorkspaceKey {
        host: HostId("host".into()),
        id: "w".into(),
    });
    tabs.go_to(Subject::Agent("parent".into()));
    tabs.go_to_in_narrow(subject("a"), None, false);
    tabs.go_to_in_narrow(subject("b"), Some(&subject("a")), false);
    let see = |person: &mut Person, tabs: &Tabs| {
        let all = person.sheets.clone();
        person.driver.update(|window, cx| {
            let shown = |sheet: &paseo_workspaces::TabSheet| Shown {
                subject: sheet.subject().clone(),
                header: PaneHeader {
                    may_be_tab: sheet.may_be_tab(),
                    ..file("a")
                },
                content: cx.new(|_| Lines).into(),
            };
            let shown = tabs.sheets().iter().map(shown).collect();
            all.update(cx, |all, cx| all.show(shown, window, cx));
        });
        person.rest();
    };
    see(&mut person, &tabs);
    assert!(person.place("a").is_some() && person.place("b").is_some());
    // The first is in one already, so the other one leaves.
    tabs.go_to_in_narrow(subject("a"), None, false);
    see(&mut person, &tabs);
    assert!(person.place("a").is_some() && person.place("b").is_none());
    person.driver.click(&names::CLOSE);
    person.rest();
    for event in person.heard() {
        if let TabSheetsEvent::Close(subject) = event {
            tabs.close_sheet(&subject);
        }
    }
    see(&mut person, &tabs);
    assert!(tabs.sheets().is_empty() && person.place("a").is_none());
}

/// With a list of subagents, which open in its place.
struct Parent {
    driver: Driver,
    track: Entity<TrackView>,
    closed: Rc<RefCell<Vec<Child>>>,
}

fn child(id: &str) -> Child {
    Child::OfProvider(id.into())
}

fn track(ids: &[&str]) -> Track {
    let subagent = |id: &&str| {
        let time = "2026-01-01T00:00:00.000Z";
        let said = json!({
            "id": id, "parentAgentId": "parent", "provider": "mock", "title": id,
            "description": null, "status": "running", "createdAt": time, "updatedAt": time,
            "toolCallId": null,
        });
        Subagent {
            said: serde_json::from_value(said).expect("a subagent"),
            is_put_away: false,
        }
    };
    let all = Subagents::new(true, ids.iter().map(subagent));
    let host = HostId("host".into());
    let rows = rows(&Of::Agent("parent".into()), &host, [].into_iter(), &all);
    let row = |row| TrackRow {
        row,
        facts: None,
        elsewhere: None,
        other_host: None,
    };
    Track {
        rows: rows.into_iter().map(row).collect(),
        ..Track::default()
    }
}

impl Parent {
    fn new() -> Self {
        let made = Rc::new(RefCell::new(None));
        let closed = Rc::<RefCell<Vec<_>>>::default();
        let (out, gone) = (made.clone(), Rc::clone(&closed));
        let mut driver = Driver::open(PHONE, Preference::Auto, move |window, cx| {
            let view =
                cx.new(|cx| TrackView::new(|_| Zoned::now().with_time_zone(TimeZone::UTC), cx));
            view.update(cx, |view, cx| {
                view.show(track(&["a", "b"]), window, cx);
                view.open_in_place(vec![child("a")], cx);
            });
            let hear = |_: &mut Page<_>,
                        track: &Entity<TrackView>,
                        event: &TrackEvent,
                        window: &mut Window,
                        cx: &mut Context<Page<TrackView>>| {
                let TrackEvent::Open(child) = event else {
                    return;
                };
                if *child != self::child("a") {
                    return;
                }
                let content = cx.new(|_| Lines);
                let pane = cx.new(|cx| SheetPane::new(agent("A"), content, cx).with_back());
                let list = track.clone();
                let answer = move |_: &mut Page<_>,
                                   _: &Entity<SheetPane>,
                                   event: &PaneEvent,
                                   window: &mut Window,
                                   cx: &mut Context<Page<TrackView>>| {
                    list.update(cx, |list, cx| match event {
                        PaneEvent::Back => list.show_page(None, cx),
                        _ => list.close(window, cx),
                    });
                };
                cx.subscribe_in(&pane, window, answer).detach();
                let page = Some((child.clone(), AnyView::from(pane)));
                track.update(cx, |track, cx| track.show_page(page, cx));
            };
            cx.subscribe_in(&view, window, hear).detach();
            cx.subscribe(&view, move |_, _, PageClosed(child): &PageClosed, _| {
                gone.borrow_mut().push(child.clone());
            })
            .detach();
            out.replace(Some(view.clone()));
            Page(view)
        });
        driver.click(&SUBAGENTS);
        driver.wait(Duration::from_secs(1));
        Self {
            driver,
            track: made.take().expect("it was made"),
            closed,
        }
    }

    fn click(&mut self, name: &Name) {
        self.driver.click(name);
        self.driver.wait(Duration::from_secs(1));
    }

    fn has(&mut self, name: &Name) -> bool {
        self.driver.find(name).is_some()
    }
}

#[test]
fn a_subagent_opens_in_the_place_of_its_list() {
    let (a, b) = (Name::of(SUBAGENT, "a"), Name::of(SUBAGENT, "b"));
    let mut parent = Parent::new();
    parent.click(&a);
    assert!(parent.has(&names::HEADER) && !parent.has(&a));
    let header = parent.driver.find(&names::HEADER).expect("a header");
    let above = 844. * 0.08 + 24.;
    assert!((f32::from(header.top()) - above).abs() < 1., "{header:?}");
    parent.click(&names::BACK);
    assert!(parent.has(&a) && !parent.has(&names::HEADER));
    assert!(parent.closed.take().is_empty());
    parent.click(&a);
    parent.click(&names::CLOSE);
    assert!(!parent.has(&a) && !parent.has(&names::HEADER));
    assert_eq!(parent.closed.take(), [child("a")]);
    // The list comes first again.
    parent.click(&SUBAGENTS);
    assert!(parent.has(&a));
    // One that is a tab leaves the list.
    parent.click(&b);
    assert!(!parent.has(&b));
}

#[test]
fn the_list_comes_back_if_the_subagent_is_gone() {
    let mut parent = Parent::new();
    parent.click(&Name::of(SUBAGENT, "a"));
    let view = parent.track.clone();
    parent.driver.update(|window, cx| {
        view.update(cx, |view, cx| view.show(track(&["b"]), window, cx));
    });
    parent.driver.wait(Duration::from_secs(1));
    assert!(parent.has(&Name::of(SUBAGENT, "b")) && !parent.has(&names::HEADER));
    assert_eq!(parent.closed.take(), [child("a")]);
}
