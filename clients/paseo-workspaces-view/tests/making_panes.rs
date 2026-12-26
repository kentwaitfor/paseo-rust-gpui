//! Makes panes, and moves tabs between them, as a person would with the mouse.

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::rc::Rc;

use gpui::prelude::*;
use gpui::{AnyView, App, Bounds, Context, Entity, Pixels, Point, Window, div, point, px, size};
use jiff::Timestamp;
use jiff::tz::TimeZone;
use paseo_shortcuts::Action;
use paseo_ui::driver::Driver;
use paseo_ui::icon::Icon;
use paseo_ui::names::Name;
use paseo_ui::theme::Preference;
use paseo_workspaces::{
    DropPlace, HostId, Insertion, Launch, PaneId, Side, Subject, Surroundings, Tab, TabDrop, Tabs,
    WorkspaceKey,
};
use paseo_workspaces_view::names::{self, pane, tab};
use paseo_workspaces_view::{
    Archived, ArchivedAgent, ArchivedEvent, Extent, NewTab, NewTabs, PaneKey, PanesEvent,
    PanesView, TabsEvent, TabsView, TerminalProfile,
};

/// A row of tabs over nothing.
struct Pane(Entity<TabsView>);

impl Render for Pane {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div().size_full().flex().flex_col().child(self.0.clone())
    }
}

struct Page(Entity<PanesView>);

impl Render for Page {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div().size_full().child(self.0.clone())
    }
}

struct Person {
    driver: Driver,
    view: Entity<PanesView>,
    rows: BTreeMap<PaneId, Entity<TabsView>>,
    tabs: Tabs,
    heard: Rc<RefCell<Vec<PanesEvent>>>,
    wanted: Rc<RefCell<Vec<TabsEvent>>>,
}

fn terminal(id: &str) -> Subject {
    Subject::Terminal(id.into())
}

fn row(panes: &Entity<PanesView>, id: &PaneId, cx: &mut App) -> Entity<TabsView> {
    let clock = |_: &App| {
        let now = Timestamp::from_second(600).expect("a time");
        now.to_zoned(TimeZone::UTC)
    };
    cx.new(|cx| {
        let mut row = TabsView::new(clock, cx);
        row.in_pane(id.clone(), panes, cx);
        row
    })
}

impl Person {
    /// Two panes beside each other: `a` and `b` on the left, `c` and `d` on the right, which has the
    /// focus.
    fn beside() -> Self {
        let workspace = WorkspaceKey {
            host: HostId("host".into()),
            id: "here".into(),
        };
        let mut tabs = Tabs::new(workspace);
        for id in ["a", "b", "c"] {
            tabs.go_to(terminal(id));
        }
        let left = tabs.paned().panes().focused().clone();
        tabs.split_with(&terminal("c"), &left, Side::Right);
        tabs.go_to(terminal("d"));
        Self::with(tabs)
    }

    fn with(tabs: Tabs) -> Self {
        let made = Rc::new(RefCell::new(None));
        let heard = Rc::<RefCell<Vec<_>>>::default();
        let (out, events) = (made.clone(), Rc::clone(&heard));
        let driver = Driver::open(size(px(1001.), px(436.)), Preference::Auto, move |_, cx| {
            let view = cx.new(|_| PanesView::new());
            cx.subscribe(&view, move |_: &mut Page, _, event: &PanesEvent, _| {
                events.borrow_mut().push(event.clone());
            })
            .detach();
            out.replace(Some(view.clone()));
            Page(view)
        });
        let mut own = Self {
            driver,
            view: made.take().expect("it was made"),
            rows: BTreeMap::new(),
            tabs,
            heard,
            wanted: Rc::default(),
        };
        own.show();
        own
    }

    fn show(&mut self) {
        let paned = self.tabs.paned().clone();
        let (view, rows, wanted) = (&self.view, &mut self.rows, &self.wanted);
        let workspace = WorkspaceKey {
            host: HostId("host".into()),
            id: "here".into(),
        };
        self.driver.update(|window, cx| {
            let ids = paned.panes().open().into_iter().cloned();
            let contents = ids.map(|id| {
                let row = rows.entry(id.clone()).or_insert_with(|| {
                    let row = row(view, &id, cx);
                    let wanted = Rc::clone(wanted);
                    cx.subscribe(&row, move |_, event: &TabsEvent, _| {
                        wanted.borrow_mut().push(event.clone());
                    })
                    .detach();
                    row
                });
                let shown = paned.row(&id).iter().map(|subject| Tab {
                    subject: subject.clone(),
                    title: Some("A title of some length".into()),
                    state: None,
                    provider: None,
                    is_selected: paned.selected_in(&id) == Some(subject),
                    is_unsaved: false,
                    setup: None,
                    last_activity: None,
                    address: None,
                });
                let shown = shown.collect();
                row.update(cx, |row, cx| row.show(shown, cx));
                let content = cx.new(|_| Pane(row.clone()));
                (id, AnyView::from(content))
            });
            let contents = contents.collect();
            view.update(cx, |view, cx| {
                view.show(&workspace, paned.panes(), Extent::All, contents, window, cx);
            });
        });
    }

    fn panes(&self) -> Vec<PaneId> {
        self.tabs
            .paned()
            .panes()
            .open()
            .into_iter()
            .cloned()
            .collect()
    }

    fn place(&mut self, id: &str) -> Bounds<Pixels> {
        self.driver.find(&tab(&terminal(id))).expect("a tab")
    }

    /// Takes hold of a tab in its middle, and moves it here.
    fn carry(&mut self, id: &str, to: Point<Pixels>) {
        let start = self.place(id).center();
        self.driver.carry(start, to);
    }

    fn let_go(&mut self, at: Point<Pixels>) -> Option<TabDrop> {
        self.driver.let_go(at);
        let dropped = self.heard.take().into_iter().find_map(|event| match event {
            PanesEvent::Dropped { tab, drop } => Some((tab, drop)),
            _ => None,
        });
        let (tab, drop) = dropped?;
        self.tabs.drop_tab(&tab, &drop);
        self.show();
        Some(drop)
    }

    fn row_of(&self, pane: &PaneId) -> Vec<Subject> {
        self.tabs.paned().row(pane).to_vec()
    }
}

#[test]
fn a_dragged_tab_shows_where_it_goes_between_others() {
    let mut own = Person::beside();
    let [left, right] = &own.panes()[..] else {
        panic!("there are two");
    };
    let (left, right) = (left.clone(), right.clone());
    let over = own.place("d");
    let after = point(over.center().x + px(1.), over.center().y);
    own.carry("a", after);
    let ghost = own.driver.find(&names::DRAGGED_TAB).expect("it moves");
    assert_eq!(ghost.center().x, after.x);
    let mark = own.driver.find(&names::DROP_MARK).expect("a mark");
    assert_eq!((mark.left(), mark.size.width), (over.right(), px(4.)));
    assert_eq!(own.driver.find(&names::DROP_PREVIEW), None);

    let place = Insertion { mark: 2, index: 2 };
    let drop = TabDrop::InRow {
        pane: right.clone(),
        place,
    };
    assert_eq!(own.let_go(after), Some(drop));
    assert_eq!(own.row_of(&left), [terminal("b")]);
    assert_eq!(own.row_of(&right), ["c", "d", "a"].map(terminal));
    assert_eq!(own.driver.find(&names::DRAGGED_TAB), None);
    assert_eq!(own.driver.find(&names::DROP_MARK), None);
    assert!(
        own.wanted.take().is_empty(),
        "the end of a drag is no press"
    );
}

#[test]
fn a_tab_gets_a_pane_of_its_own_where_it_is_let_go() {
    let mut own = Person::beside();
    let left = own.panes()[0].clone();
    // The place below the tabs is 400 points high.
    let below = point(px(250.), px(420.));
    own.carry("d", below);
    let shown = own.driver.find(&names::DROP_PREVIEW).expect("a preview");
    let half = Bounds::new(point(px(0.), px(236.)), size(px(500.), px(200.)));
    assert_eq!(shown, half);
    let place = DropPlace::Beside(Side::Below);
    let drop = TabDrop::On { pane: left, place };
    assert_eq!(own.let_go(below), Some(drop));
    let panes = own.panes();
    assert_eq!(own.row_of(&panes[1]), [terminal("d")]);
    let place = own.driver.find(&pane(&panes[1])).expect("the new pane");
    assert_eq!((place.left(), place.size.width), (px(0.), px(500.)));
}

#[test]
fn a_drag_needs_some_way_and_escape_ends_it() {
    let mut own = Person::beside();
    let near = own.place("a").center() + point(px(8.), px(0.));
    own.carry("a", near);
    assert_eq!(own.driver.find(&names::DRAGGED_TAB), None);
    assert_eq!(own.let_go(near), None);
    assert_eq!(own.wanted.take(), [TabsEvent::Select(terminal("a"))]);

    let far = point(px(250.), px(236.));
    own.carry("a", far);
    assert!(own.driver.find(&names::DRAGGED_TAB).is_some());
    own.driver.press("escape");
    assert_eq!(own.driver.find(&names::DRAGGED_TAB), None);
    assert_eq!(own.let_go(far), None);
}

impl Person {
    fn focus(&mut self, id: &str) {
        for _ in 0..20 {
            if self.driver.has_focus(&tab(&terminal(id))) {
                return;
            }
            self.driver.update(|window, cx| window.focus_next(cx));
            self.driver.wait(std::time::Duration::ZERO);
        }
        panic!("the keyboard does not come to {id}");
    }

    fn dropped(&mut self) -> Option<TabDrop> {
        self.let_go(point(px(500.), px(300.)))
    }
}

#[test]
fn the_keyboard_drags_a_tab_between_others() {
    let mut own = Person::beside();
    let right = own.panes()[1].clone();
    own.focus("a");
    own.driver.press("space");
    assert!(own.driver.find(&names::DRAGGED_TAB).is_some());
    assert_eq!(own.wanted.take(), [], "it is no press");
    let over = own.place("c");
    own.driver.press("right right");
    let ghost = own.driver.find(&names::DRAGGED_TAB).expect("it moves");
    assert!(
        (ghost.left() - over.left()).abs() < px(3.),
        "{ghost:?} {over:?}"
    );
    // The mouse does nothing meanwhile.
    own.driver.move_mouse(point(px(300.), px(300.)));
    assert_eq!(own.driver.find(&names::DRAGGED_TAB), Some(ghost));
    own.driver.press("tab");
    let place = Insertion { mark: 1, index: 1 };
    let drop = TabDrop::InRow {
        pane: right.clone(),
        place,
    };
    assert_eq!(own.dropped(), Some(drop));
    assert_eq!(own.row_of(&right), ["c", "a", "d"].map(terminal));
    assert_eq!(own.driver.find(&names::DRAGGED_TAB), None);
}

/// As in Paseo, where it is a mistake.
#[test]
fn space_and_enter_press_a_tab_that_is_in_the_air() {
    for key in ["space", "enter"] {
        let mut own = Person::beside();
        own.focus("a");
        own.driver.press(key);
        assert_eq!(own.wanted.take(), []);
        own.driver.press(key);
        assert_eq!(own.wanted.take(), [TabsEvent::Select(terminal("a"))]);
        assert!(own.driver.find(&names::DRAGGED_TAB).is_some());
        own.driver.press("escape");
        assert_eq!(own.driver.find(&names::DRAGGED_TAB), None);
        assert_eq!(own.dropped(), None);
    }
}

#[test]
fn a_window_of_another_size_ends_a_drag() {
    let mut own = Person::beside();
    own.focus("a");
    own.driver.press("enter");
    own.driver.resize(size(px(1011.), px(436.)));
    assert_eq!(own.driver.find(&names::DRAGGED_TAB), None);
    let far = point(px(250.), px(236.));
    own.carry("a", far);
    assert!(own.driver.find(&names::DRAGGED_TAB).is_some());
    own.driver.resize(size(px(1001.), px(436.)));
    assert_eq!(own.driver.find(&names::DRAGGED_TAB), None);
    assert_eq!(own.let_go(far), None);
}

#[test]
fn a_window_that_nobody_sees_ends_a_drag() {
    let mut own = Person::beside();
    let far = point(px(250.), px(236.));
    own.focus("a");
    own.driver.press("enter");
    for is_by_mouse in [false, true] {
        if is_by_mouse {
            own.carry("a", far);
        }
        assert!(own.driver.find(&names::DRAGGED_TAB).is_some());
        own.driver.hide(true);
        own.driver.hide(false);
        assert_eq!(own.driver.find(&names::DRAGGED_TAB), None);
    }
    assert_eq!(own.let_go(far), None);
}

#[test]
fn a_tab_that_is_held_at_the_end_of_a_full_row_scrolls_it() {
    let mut tabs = Person::beside().tabs;
    for number in 0..12 {
        tabs.go_to(terminal(&format!("more-{number}")));
    }
    let mut own = Person::with(tabs);
    own.driver.wait(std::time::Duration::from_millis(100));
    let before = own.place("more-11");
    let row = own.driver.find(&pane(&own.panes()[1])).expect("the pane");
    let end = point(row.left() + px(6.), px(18.));
    own.carry("more-11", end);
    own.driver.wait(std::time::Duration::from_millis(600));
    let after = own.place("more-11");
    assert!(
        after.left() > before.left() + px(200.),
        "{before:?} {after:?}"
    );
}

#[test]
fn one_pane_can_hide_the_others_for_a_while() {
    let mut own = Person::beside();
    let panes = own.panes();
    let row = own.driver.find(&names::MAXIMIZE_PANE).expect("a button");
    assert_eq!(row.size, size(px(20.), px(20.)));
    own.driver.click(&names::MAXIMIZE_PANE);
    let place = |own: &mut Person, at: usize| own.driver.find(&pane(&panes[at]));
    let whole = Bounds::new(point(px(0.), px(0.)), size(px(1001.), px(436.)));
    let shown = [place(&mut own, 0), place(&mut own, 1)];
    assert_eq!(shown.iter().flatten().collect::<Vec<_>>(), [&whole]);
    own.show();
    assert_eq!([place(&mut own, 0), place(&mut own, 1)], shown);
    own.driver.click(&names::RESTORE_PANE);
    assert_eq!(place(&mut own, 1).map(|place| place.left()), Some(px(501.)));

    own.driver.click(&names::MAXIMIZE_PANE);
    let hidden = panes[usize::from(shown[0].is_some())].clone();
    own.tabs.close_pane(&hidden);
    own.show();
    assert_eq!(own.driver.find(&names::MAXIMIZE_PANE), None);
    assert_eq!(own.driver.find(&names::RESTORE_PANE), None);
}

#[test]
fn a_menu_puts_another_pane_beside_or_below() {
    let mut own = Person::beside();
    for (item, side) in [
        (names::SPLIT_RIGHT, Side::Right),
        (names::SPLIT_DOWN, Side::Below),
    ] {
        own.driver.click(&names::SPLIT_MENU_BUTTON);
        own.driver.click(&item);
        assert_eq!(own.wanted.take(), [TabsEvent::Split(side)]);
    }
}

#[test]
fn the_menu_for_new_tabs_has_what_a_workspace_offers() {
    let mut own = Person::beside();
    let agent = ArchivedAgent {
        id: "old".into(),
        title: None,
        icon: Icon::Bot,
        archived_at: Timestamp::from_second(0).expect("a time"),
    };
    let new = NewTabs {
        profiles: vec![TerminalProfile {
            id: "shell".into(),
            name: "Shell".into(),
            icon: None,
        }],
        is_making_terminal: false,
        around: Surroundings {
            is_repository: true,
            has_browser: true,
            ..Surroundings::default()
        },
        archived: Some(Archived::Agents(vec![agent])),
    };
    let rows: Vec<_> = own.rows.values().cloned().collect();
    own.driver.update(|_, cx| {
        for row in rows {
            row.update(cx, |row, cx| row.offer(new.clone(), cx));
        }
    });
    let mut press = |items: &[Name]| {
        own.driver.click(&names::NEW_TAB);
        items.iter().for_each(|item| own.driver.click(item));
        own.wanted.take()
    };
    let changes = TabsEvent::New(NewTab::Launch(Launch::Diff));
    assert_eq!(press(&[names::NEW_DIFF]), [changes]);
    assert_eq!(press(&[names::EDIT_PROFILES]), [TabsEvent::EditProfiles]);
    let archived = [names::ARCHIVED_AGENTS, names::archived_agent("old")];
    let open = ArchivedEvent::Open("old".into());
    assert_eq!(press(&archived), [TabsEvent::Archived(open)]);
}

#[test]
fn keys_for_panes_have_a_side() {
    let right = PaneKey::of(Action::SplitRight);
    assert_eq!(right, Some(PaneKey::Split(Side::Right)));
    let up = PaneKey::of(Action::MoveTabUp);
    assert_eq!(up, Some(PaneKey::MoveTab(Side::Above)));
    assert_eq!(PaneKey::of(Action::CloseTab), None);
}
