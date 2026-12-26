//! Several panes of a workspace beside each other, each with tabs of its own.

use std::rc::Rc;
use std::sync::Arc;

use gpui::{Bounds, Pixels, Point, point, px};
use paseo_client::chats::{self, OpenChat, ShownChat, Status};
use paseo_composer_view::names as composer;
use paseo_ui::names::Name;
use paseo_ui::storage::Storage;
use paseo_workspaces::{GroupId, PaneId};
use paseo_workspaces_view::names as list;
use serde_json::{Value, json};

use super::{App, Memory, PHONE, WIDE, agent, agent_tab, granted, host, row, terminal};

const LAYOUTS: &str = "workspace-layout-state";

pub(super) fn tab(kind: &str, id: &str) -> Value {
    json!({
        "tabId": format!("{kind}_{id}"), "target": { "kind": kind, format!("{kind}Id"): id },
        "createdAt": 0,
    })
}

pub(super) fn left() -> Name {
    list::pane(&PaneId("main".into()))
}

pub(super) fn right() -> Name {
    list::pane(&PaneId("pane_1".into()))
}

fn divider() -> Name {
    list::pane_divider(&GroupId("group_1".into()), 0)
}

/// Workspace "one" with these tabs in two panes beside each other, of which the left one has the
/// focus. What is beside them stays hidden.
pub(super) fn kept(main: &[Value], beside: &[Value]) -> Rc<Memory> {
    let pane = |id: &str, tabs: &[Value]| {
        json!({ "kind": "pane", "pane": {
            "id": id, "tabs": tabs, "tabIds": tabs.iter().map(|tab| &tab["tabId"]).collect::<Vec<_>>(),
            "focusedTabId": tabs[0]["tabId"],
        } })
    };
    let work = json!({ "kind": "group", "group": {
        "id": "group_1", "direction": "horizontal", "sizes": [0.5, 0.5],
        "children": [pane("main", main), pane("pane_1", beside)],
    } });
    let files = json!({ "kind": "pane", "pane": {
        "id": "explorer", "tabs": [], "tabIds": [], "focusedTabId": null, "hidden": true,
    } });
    let root = json!({ "kind": "group", "group": {
        "id": "workspace-root", "direction": "horizontal", "sizes": [0.78, 0.22],
        "children": [work, files],
    } });
    let layout = json!({ "root": root, "focusedPaneId": "main" });
    let state = json!({ "layoutByWorkspace": { "host:one": layout } });
    let kept = Rc::new(Memory::default());
    let text = json!({ "state": state, "version": 2 }).to_string();
    kept.write(LAYOUTS, &text);
    kept
}

impl App {
    pub(super) fn place(&mut self, name: &Name) -> Bounds<Pixels> {
        self.driver.find(name).expect("it is to see")
    }

    /// In the upper half of a pane, where no control is.
    pub(super) fn within(&mut self, pane: &Name) -> Point<Pixels> {
        let place = self.place(pane);
        point(place.center().x, place.top() + px(150.))
    }

    /// The daemon has loaded the chats of these agents.
    pub(super) fn load_all(&mut self, agents: &[&str]) {
        let chat = |id: &&str| {
            let mut open = OpenChat::default();
            open.is_synced = true;
            let open = Some(Arc::new(open));
            let status = Status::Ready;
            ((*id).to_owned(), ShownChat { status, open })
        };
        let chats: chats::Shown = agents.iter().map(chat).collect();
        let screens = self.screens.clone();
        self.driver.update(|window, cx| {
            screens.update(cx, |screens, cx| {
                screens.follow_chats(&host(), chats, window, cx)
            });
        });
    }

    fn told_once(&self, what: &str) -> bool {
        self.asked
            .take()
            .iter()
            .filter(|told| *told == what)
            .count()
            == 1
    }
}

/// The chats with "a" and "b" beside each other.
fn two_chats() -> App {
    let kept = kept(&[tab("agent", "a")], &[tab("agent", "b")]);
    let mut app = App::open_again(WIDE, &kept);
    app.tell(["a", "b"].map(|id| agent(id, "one", &json!({}))).into());
    app.driver.click(&row("one"));
    // The card of the workspace goes when the mouse leaves its row.
    let beside = app.within(&right());
    app.driver.move_mouse(beside);
    app.settle();
    app
}

#[test]
fn two_chats_are_to_see_at_once() {
    let mut app = two_chats();
    assert!(app.told_once("view a b"), "both are kept up to date");
    let folders = app.asked.folders.borrow().clone();
    assert_eq!(folders, [Some("/".into())], "they share their folder");
    app.load_all(&["a", "b"]);
    let (one, other) = (app.place(&left()), app.place(&right()));
    assert_eq!(one.right() + px(1.), other.left());
    assert_eq!(one.size, other.size);
    for (tab, pane) in [("a", one), ("b", other)] {
        let tab = app.place(&agent_tab(tab));
        assert!(pane.contains(&tab.center()));
    }

    // The keyboard is with the pane that has the focus, and goes with a press to the other one.
    app.driver.type_text("for a");
    app.driver.press("enter");
    let beside = app.within(&right());
    app.asked.take();
    app.driver.click_at(beside);
    app.driver.type_text("for b");
    app.driver.press("enter");
    let told = app.asked.take();
    assert!(told.contains(&"send b: for b".into()), "{told:?}");
    assert!(
        !told.iter().any(|told| told.starts_with("view")),
        "{told:?}"
    );
    let beside = app.within(&left());
    app.driver.click_at(beside);
    app.driver.type_text("again");
    app.driver.press("enter");
    let told = app.asked.take();
    assert!(told.contains(&"send a: again".into()), "{told:?}");
}

#[test]
fn each_chat_has_its_own_queue() {
    let mut app = two_chats();
    app.load_all(&["a", "b"]);
    let (one, other) = (app.place(&left()), app.place(&right()));
    app.queue("a", &["first"]);
    app.queue("b", &["second"]);
    let place = app.place(&composer::cancel("first")).center();
    assert!(one.contains(&place));
    let place = app.place(&composer::cancel("second")).center();
    assert!(other.contains(&place));
    app.asked.take();
    app.driver.click(&composer::cancel("second"));
    assert_eq!(app.asked.take(), ["cancel b second"]);
    // Somebody else let more wait, and took one back.
    app.queue("a", &["first", "elsewhere"]);
    assert!(app.is_there(&composer::cancel("elsewhere")));
    app.queue("a", &["elsewhere"]);
    assert!(!app.is_there(&composer::cancel("first")));
    assert!(app.is_there(&composer::cancel("elsewhere")));
}

#[test]
fn a_new_tab_opens_in_its_own_pane() {
    let mut app = two_chats();
    app.load_all(&["a", "b"]);
    app.list("one", &[]);
    let beside = app.within(&right());
    app.driver.click_at(beside);
    app.asked.take();
    app.driver.press("ctrl-shift-`");
    app.settle();
    let new = app.place(&terminal("new"));
    assert!(app.place(&right()).contains(&new.center()));
    assert!(app.is_there(&agent_tab("a")));
}

#[test]
fn a_pane_goes_with_its_last_tab() {
    let kept = kept(&[tab("terminal", "t")], &[tab("terminal", "u")]);
    let mut app = App::open_again(WIDE, &kept);
    app.tell(vec![]);
    app.driver.click(&row("one"));
    app.list("one", &["t", "u"]);
    let whole = app.place(&left()).size.width + app.place(&right()).size.width;
    app.list("one", &["t"]);
    assert!(!app.is_there(&right()));
    assert_eq!(app.place(&left()).size.width, whole + px(1.));
    // The first one stays.
    app.list("one", &[]);
    assert!(app.is_there(&left()));
}

#[test]
fn two_terminals_run_side_by_side() {
    let kept = kept(&[tab("terminal", "t")], &[tab("terminal", "u")]);
    let mut app = App::open_again(WIDE, &kept);
    app.tell(vec![]);
    app.driver.click(&row("one"));
    app.list("one", &["t", "u"]);
    assert_eq!(app.attached(), ["t", "u"]);
    app.show("t", granted("t"));
    app.show("u", granted("u"));
    app.asked.take();
    app.driver.type_text("x");
    assert_eq!(app.asked.take(), ["type t x"]);
    let beside = app.within(&right());
    app.driver.click_at(beside);
    app.asked.take();
    app.driver.type_text("x");
    assert_eq!(app.asked.take(), ["type u x"]);
}

#[test]
fn the_divider_stays_where_the_user_put_it() {
    let kept = kept(&[tab("agent", "a")], &[tab("agent", "b")]);
    let open = || {
        let mut app = App::open_again(WIDE, &kept);
        app.tell(["a", "b"].map(|id| agent(id, "one", &json!({}))).into());
        app.driver.click(&row("one"));
        app
    };
    let mut app = open();
    let before = app.place(&left()).size.width;
    app.driver.drag(&divider(), 100);
    let after = app.place(&left()).size.width;
    assert!(
        (after - before - px(100.)).abs() < px(2.),
        "{before} {after}"
    );
    let mut app = open();
    assert_eq!(app.place(&left()).size.width, after);
}

#[test]
fn a_narrow_window_has_one_pane() {
    let mut app = two_chats();
    app.load_all(&["a", "b"]);
    let beside = app.within(&right());
    app.driver.click_at(beside);
    app.asked.take();
    app.driver.resize(PHONE);
    assert!(!app.is_there(&left()) && app.is_there(&right()));
    assert!(app.told_once("view b"));
    app.driver.resize(WIDE);
    assert!(app.is_there(&left()) && app.is_there(&right()));
    assert!(app.told_once("view a b"));
}
