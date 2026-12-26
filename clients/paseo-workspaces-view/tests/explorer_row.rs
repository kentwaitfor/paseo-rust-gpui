//! The row of the explorer, which takes tabs from the panes and gives them back.

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::rc::Rc;

use gpui::prelude::*;
use gpui::{AnyView, App, Context, Entity, Pixels, Point, Window, div, point, px, size};
use jiff::Timestamp;
use jiff::tz::TimeZone;
use paseo_ui::driver::Driver;
use paseo_ui::names::Name;
use paseo_ui::theme::Preference;
use paseo_workspaces::{
    Dock, ExplorerView, HostId, Insertion, Launch, Subject, Surroundings, Tab, TabDrop, Tabs,
    WorkspaceKey,
};
use paseo_workspaces_view::names::{self, close_tab, new_tab, tab, tab_menu_item};
use paseo_workspaces_view::{
    Extent, NewTab, NewTabs, PanesEvent, PanesView, TabsEvent, TabsView, TerminalProfile,
};

const PANES: f32 = 600.;
const EXPLORER: f32 = 400.;

/// The panes, and beside them the row as it is in the explorer.
struct Page {
    panes: Entity<PanesView>,
    main: Entity<TabsView>,
    explorer: Entity<TabsView>,
    heard: Rc<RefCell<Vec<PanesEvent>>>,
    wanted: Rc<RefCell<Vec<TabsEvent>>>,
}

struct Main(Entity<TabsView>);

impl Render for Main {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div().size_full().flex().flex_col().child(self.0.clone())
    }
}

impl Render for Page {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let explorer = div().h(px(36.)).child(self.explorer.clone());
        div()
            .size_full()
            .flex()
            .child(div().flex_1().min_w_0().h_full().child(self.panes.clone()))
            .child(div().flex_none().w(px(EXPLORER)).h_full().child(explorer))
    }
}

struct Person {
    driver: Driver,
    page: Entity<Page>,
    tabs: Tabs,
    extent: Extent,
}

fn terminal(id: &str) -> Subject {
    Subject::Terminal(id.into())
}

impl Person {
    /// `a` and `b` in the only pane, the files, the changes and the pull request in the explorer.
    fn come(width: f32) -> Self {
        let mut tabs = Tabs::new(WorkspaceKey {
            host: HostId("host".into()),
            id: "here".into(),
        });
        tabs.go_to(terminal("a"));
        tabs.go_to(terminal("b"));
        tabs.open_explorer(true);
        tabs.go_to_in_explorer(&Subject::PULL_REQUEST);
        let made = Rc::new(RefCell::new(None));
        let out = made.clone();
        let size = size(px(width), px(436.));
        let driver = Driver::open(size, Preference::Auto, move |_, cx| {
            let clock = |_: &App| {
                let now = Timestamp::from_second(600).expect("a time");
                now.to_zoned(TimeZone::UTC)
            };
            let row = |cx: &mut Context<Page>| cx.new(|cx| TabsView::new(clock, cx));
            let page = Page {
                panes: cx.new(|_| PanesView::new()),
                main: row(cx),
                explorer: row(cx),
                heard: Rc::default(),
                wanted: Rc::default(),
            };
            let heard = Rc::clone(&page.heard);
            cx.subscribe(&page.panes, move |_, _, event: &PanesEvent, _| {
                heard.borrow_mut().push(event.clone());
            })
            .detach();
            let wanted = Rc::clone(&page.wanted);
            cx.subscribe(&page.explorer, move |_, _, event: &TabsEvent, _| {
                wanted.borrow_mut().push(event.clone());
            })
            .detach();
            out.replace(Some(cx.entity()));
            page
        });
        let mut own = Self {
            driver,
            page: made.take().expect("it was made"),
            tabs,
            extent: if width < 600. {
                Extent::Narrow
            } else {
                Extent::All
            },
        };
        own.show();
        own
    }

    fn show(&mut self) {
        let (paned, extent) = (self.tabs.paned().clone(), self.extent);
        let (workspace, page) = (self.tabs.workspace().clone(), self.page.clone());
        self.driver.update(|window, cx| {
            let (panes, main, explorer) = {
                let page = page.read(cx);
                (
                    page.panes.clone(),
                    page.main.clone(),
                    page.explorer.clone(),
                )
            };
            let docked = paned.panes().docked().expect("the explorer").clone();
            let first = paned.panes().focused().clone();
            main.update(cx, |row, cx| row.in_pane(first.clone(), &panes, cx));
            explorer.update(cx, |row, cx| row.in_explorer(docked.clone(), &panes, cx));
            for (id, row) in [(&first, &main), (&docked, &explorer)] {
                let shown = paned.row(id).iter().map(|subject| Tab {
                    subject: subject.clone(),
                    title: Some("A title".into()),
                    state: None,
                    provider: None,
                    is_selected: paned.selected_in(id) == Some(subject),
                    is_unsaved: false,
                    setup: None,
                    last_activity: None,
                    address: None,
                });
                let shown = shown.collect();
                row.update(cx, |row, cx| row.show(shown, cx));
            }
            let content = AnyView::from(cx.new(|_| Main(main.clone())));
            let contents = BTreeMap::from([(first, content)]);
            panes.update(cx, |view, cx| {
                view.show(&workspace, paned.panes(), extent, contents, window, cx);
            });
        });
    }

    fn middle(&mut self, subject: &Subject) -> Point<Pixels> {
        self.driver.find(&tab(subject)).expect("a tab").center()
    }

    fn let_go(&mut self, at: Point<Pixels>) -> Option<TabDrop> {
        self.driver.let_go(at);
        let heard = self
            .driver
            .update(|_, cx| self.page.read(cx).heard.clone())
            .take();
        heard.into_iter().find_map(|event| match event {
            PanesEvent::Dropped { drop, .. } => Some(drop),
            _ => None,
        })
    }

    fn wanted(&mut self) -> Vec<TabsEvent> {
        let page = self.page.clone();
        self.driver
            .update(|_, cx| page.read(cx).wanted.clone())
            .take()
    }

    fn sees(&mut self, name: &Name) -> bool {
        self.driver.find(name).is_some()
    }
}

#[test]
fn a_tab_goes_from_a_pane_into_the_explorer_and_only_some_come_back() {
    let mut own = Person::come(PANES + EXPLORER);
    let docked = own.tabs.paned().panes().docked().expect("one").clone();
    let first = own.tabs.paned().panes().focused().clone();
    let start = own.middle(&terminal("a"));
    let over = own.middle(&Subject::PULL_REQUEST) + point(px(1.), px(0.));
    own.driver.carry(start, over);
    let ghost = own.driver.find(&names::DRAGGED_TAB).expect("it moves");
    assert_eq!(ghost.center().x, over.x);
    assert!(own.sees(&names::DROP_MARK));
    let at = |pane, mark, index| TabDrop::InRow {
        pane,
        place: Insertion { mark, index },
    };
    assert_eq!(own.let_go(over), Some(at(docked, 3, 3)));

    // The list of all files stays in the explorer, wherever somebody drags it.
    let start = own.middle(&Subject::FILES);
    let over = own.middle(&terminal("a"));
    let below = point(px(300.), px(236.));
    for to in [over, below] {
        own.driver.carry(start, to);
        assert!(own.sees(&names::DRAGGED_TAB));
        assert!(!own.sees(&names::DROP_MARK) && !own.sees(&names::DROP_PREVIEW));
        assert_eq!(own.let_go(to), None);
    }

    let start = own.middle(&Subject::PULL_REQUEST);
    own.driver.carry(start, over + point(px(1.), px(0.)));
    assert_eq!(
        own.let_go(over + point(px(1.), px(0.))),
        Some(at(first, 1, 1))
    );
}

#[test]
fn a_tab_stays_in_its_row_in_a_narrow_window() {
    let mut own = Person::come(590.);
    let docked = own.tabs.paned().panes().docked().expect("one").clone();
    let start = own.middle(&Subject::PULL_REQUEST);
    let below = point(px(100.), px(300.));
    own.driver.carry(start, below);
    assert!(!own.sees(&names::DROP_PREVIEW));
    assert_eq!(own.let_go(below), None);
    let first = own.tabs.paned().row(&docked)[0].clone();
    let over = own.middle(&first) - point(px(1.), px(0.));
    own.driver.carry(start, over);
    let place = Insertion { mark: 0, index: 0 };
    let drop = TabDrop::InRow {
        pane: docked,
        place,
    };
    assert_eq!(own.let_go(over), Some(drop));
}

#[test]
fn only_what_can_be_elsewhere_has_a_cross_and_a_phone_shows_none() {
    let mut own = Person::come(PANES + EXPLORER);
    for (subject, has_cross) in [
        (Subject::FILES, false),
        (Subject::CHANGES_TREE, false),
        (Subject::PULL_REQUEST, true),
    ] {
        own.driver.hover(&tab(&subject));
        assert_eq!(own.sees(&close_tab(&subject)), has_cross, "{subject:?}");
    }
    own.driver.right_click(&tab(&Subject::FILES));
    own.driver.click(&tab_menu_item(&Subject::FILES, "close"));
    let wanted = own.wanted();
    assert!(
        matches!(&wanted[..], [TabsEvent::Close(_, own)] if *own == Subject::FILES),
        "{wanted:?}"
    );

    let mut own = Person::come(590.);
    assert_eq!((own.sees(&names::EXPLORER_TABS), own.sees(&names::TABS)), (true, false));
    own.driver.hover(&tab(&Subject::PULL_REQUEST));
    assert!(!own.sees(&close_tab(&Subject::PULL_REQUEST)));
}

#[test]
fn its_menu_offers_what_the_explorer_can_show() {
    let mut own = Person::come(PANES + EXPLORER);
    let closed = Subject::FILES;
    own.tabs.close(&[closed]);
    own.show();
    let new = NewTabs {
        around: Surroundings {
            is_repository: true,
            has_pull_request: true,
            has_browser: true,
            is_compact: false,
        },
        profiles: vec![TerminalProfile {
            id: "shell".into(),
            name: "Shell".into(),
            icon: None,
        }],
        ..NewTabs::default()
    };
    let page = own.page.clone();
    own.driver.update(|_, cx| {
        let explorer = page.read(cx).explorer.clone();
        explorer.update(cx, |row, cx| row.offer(new, cx));
    });
    own.driver.click(&names::EXPLORER_NEW_TAB);
    assert!(!own.sees(&names::REOPEN_CLOSED));
    let offered = Launch::offered(
        Dock::Explorer,
        Surroundings {
            is_repository: true,
            has_pull_request: true,
            has_browser: true,
            is_compact: false,
        },
    );
    let mut last = px(0.);
    for launch in offered {
        let place = own.driver.find(&new_tab(launch));
        // It is there already.
        if launch == Launch::Changes {
            assert_eq!(place, None);
            continue;
        }
        let place = place.unwrap_or_else(|| panic!("{launch:?} is missing"));
        assert!(place.top() > last, "{launch:?}");
        last = place.top();
    }
    own.driver.click(&new_tab(Launch::Files));
    let files = NewTab::Launch(Launch::Files);
    assert_eq!(own.wanted(), [TabsEvent::New(files)]);
    assert_eq!(
        own.tabs.explorer().is_open,
        ExplorerView::Changes.is_tree(),
        "it stays open"
    );
}
