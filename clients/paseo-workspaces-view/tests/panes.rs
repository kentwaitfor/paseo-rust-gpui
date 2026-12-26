//! Uses the panes of a workspace as a person would.

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::rc::Rc;
use std::time::Duration;

use gpui::prelude::*;
use gpui::{AnyView, Bounds, Context, Entity, Pixels, Role, Window, div, point, px, size};
use paseo_ui::control::{Control, Ring};
use paseo_ui::driver::Driver;
use paseo_ui::names::{Name, Named};
use paseo_ui::pointer::Pointer;
use paseo_ui::theme::{ActiveTheme, Preference};
use paseo_workspaces::{DropPlace, GroupId, HostId, Node, PaneId, Panes, Side, WorkspaceKey};
use paseo_workspaces_view::names::{DROP_PREVIEW, pane, pane_divider, pane_divider_highlight};
use paseo_workspaces_view::{Extent, PanesEvent, PanesView, drop_preview};

/// What is in a pane: a button at its top left.
struct Content(Name);

impl Render for Content {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let button = div().named(self.0.clone()).size(px(20.)).role(Role::Button);
        let button = Control::new(self.0.clone(), button, Ring::Inside(px(0.)));
        div().size_full().child(button)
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
    panes: Panes,
    heard: Rc<RefCell<Vec<PanesEvent>>>,
}

fn button(pane: &PaneId) -> Name {
    Name::of("button", &pane.0)
}

fn workspace() -> WorkspaceKey {
    WorkspaceKey {
        host: HostId("host".into()),
        id: "here".into(),
    }
}

fn main() -> PaneId {
    PaneId(Panes::MAIN.into())
}

fn new(number: u32) -> PaneId {
    PaneId(format!("pane_{number}"))
}

fn outer() -> GroupId {
    GroupId("workspace-root".into())
}

/// The group within the outer one.
fn inner(panes: &Panes) -> GroupId {
    let Node::Group(outer) = panes.canvas() else {
        panic!("there are several panes");
    };
    let mut groups = outer.parts().iter().filter_map(|part| match &part.node {
        Node::Group(group) => Some(group.id().clone()),
        Node::Pane(_) => None,
    });
    groups.next_back().expect("one is in the other")
}

impl Person {
    fn new(panes: Panes) -> Self {
        let made = Rc::new(RefCell::new(None));
        let heard = Rc::<RefCell<Vec<_>>>::default();
        let (out, events) = (made.clone(), Rc::clone(&heard));
        let driver = Driver::open(size(px(1001.), px(801.)), Preference::Auto, move |_, cx| {
            let view = cx.new(|_| PanesView::new());
            cx.subscribe(&view, move |_: &mut Page, _, event: &PanesEvent, _| {
                events.borrow_mut().push(event.clone());
            })
            .detach();
            out.replace(Some(view.clone()));
            Page(view)
        });
        let view = made.take().expect("it was made");
        let mut person = Self {
            driver,
            view,
            panes,
            heard,
        };
        person.show();
        person
    }

    fn show(&mut self) {
        let own = self.panes.clone();
        let panes: Vec<_> = own.open().into_iter().cloned().collect();
        self.driver.update(|window, cx| {
            let contents = panes.into_iter().map(|pane| {
                let content = cx.new(|_| Content(button(&pane)));
                (pane, AnyView::from(content))
            });
            let contents: BTreeMap<_, _> = contents.collect();
            self.view.update(cx, |view, cx| {
                view.show(&workspace(), &own, Extent::All, contents, window, cx)
            });
        });
    }

    fn place(&mut self, id: &PaneId) -> Bounds<Pixels> {
        self.driver.find(&pane(id)).expect("the pane is there")
    }

    fn heard(&mut self) -> Vec<PanesEvent> {
        self.heard.take()
    }
}

/// One on the left, and two below each other on the right.
fn three() -> Panes {
    let mut panes = Panes::new();
    let right = panes.split(&main(), Side::Right).expect("there is room");
    panes.split(&right, Side::Below).expect("there is room");
    panes
}

#[test]
fn panes_share_the_place_that_the_lines_between_them_leave() {
    let mut own = Person::new(three());
    let bounds = |x, y, width, height| Bounds {
        origin: point(px(x), px(y)),
        size: size(px(width), px(height)),
    };
    assert_eq!(own.place(&main()), bounds(0., 0., 500., 801.));
    assert_eq!(own.place(&new(1)), bounds(501., 0., 500., 400.));
    assert_eq!(own.place(&new(2)), bounds(501., 401., 500., 400.));
}

#[test]
fn a_line_moves_with_the_mouse_and_is_told_when_it_is_let_go() {
    let mut own = Person::new(three());
    let line_between = pane_divider(&outer(), 0);
    let line = own.driver.find(&line_between).unwrap();
    assert_eq!((line.left(), line.size.width), (px(495.), px(10.)));
    own.driver.drag(&line_between, 0);
    assert_eq!(own.heard(), []);

    own.driver.drag(&line_between, 100);
    let told = own.heard();
    let [PanesEvent::Resized { group: id, shares }] = &told[..] else {
        panic!("it told {told:?}");
    };
    assert_eq!(*id, outer());
    let share = 0.5 + 100. / 1001.;
    assert!((shares[0] - share).abs() < 1e-6 && (shares[1] - (1. - share)).abs() < 1e-6);
    own.panes.resize(id, shares);
    own.show();
    let width = f64::from(f32::from(own.place(&main()).size.width));
    assert!((width - 1000. * share).abs() <= 1.);

    let inner = inner(&own.panes);
    own.driver.drag_down(&pane_divider(&inner, 0), -1000);
    let told = own.heard();
    let [PanesEvent::Resized { group: id, shares }] = &told[..] else {
        panic!("it told {told:?}");
    };
    assert_eq!(*id, inner);
    assert!((shares[0] - 0.1).abs() < 1e-6);
}

#[test]
fn a_line_lights_up_when_the_mouse_stays_on_it() {
    let mut own = Person::new(three());
    let light = pane_divider_highlight(&outer(), 0);
    own.driver.hover(&pane_divider(&outer(), 0));
    own.driver.wait(Duration::from_millis(100));
    assert_eq!(own.driver.find(&light), None);
    own.driver.wait(Duration::from_millis(60));
    let place = own.driver.find(&light).expect("it is lit");
    assert_eq!((place.left(), place.size.width), (px(499.), px(3.)));
    own.driver.move_mouse(point(px(100.), px(100.)));
    assert_eq!(own.driver.find(&light), None);
}

#[test]
fn a_press_in_a_pane_gives_it_the_focus_but_not_one_on_a_button() {
    let mut own = Person::new(three());
    own.driver.click(&pane(&new(2)));
    assert_eq!(own.heard(), [], "it had it already");
    own.driver.click(&pane(&new(1)));
    assert_eq!(own.heard(), [PanesEvent::Focused(new(1))]);
    own.driver.click(&button(&main()));
    assert!(own.driver.has_focus(&button(&main())));
    assert_eq!(own.heard(), []);
    own.driver.click(&pane(&main()));
    assert_eq!(own.heard(), [PanesEvent::Focused(main())]);
}

#[test]
fn a_pane_that_is_gone_makes_room() {
    let mut own = Person::new(three());
    assert!(own.panes.close(&new(1)));
    own.show();
    assert_eq!(own.driver.find(&pane(&new(1))), None);
    assert_eq!(own.place(&new(2)).size, size(px(500.), px(801.)));
}

#[test]
fn a_finger_gets_more_to_hold() {
    let mut own = Person::new(three());
    own.driver.update(|_, cx| cx.set_global(Pointer::Finger));
    own.show();
    let line = pane_divider(&outer(), 0);
    let place = own.driver.find(&line).unwrap();
    assert_eq!(place.size, size(px(24.), px(88.)));
    assert_eq!((place.left(), place.center().y), (px(488.), px(400.5)));
    own.driver.drag(&line, 100);
    assert_eq!(own.heard().len(), 1);
}

struct Dropping(DropPlace);

impl Render for Dropping {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let preview = drop_preview(self.0, cx.theme());
        div().relative().size_full().child(preview)
    }
}

#[test]
fn a_dragged_tab_shows_where_it_would_go() {
    for (place, origin, extent) in [
        (DropPlace::Middle, (8., 8.), (984., 784.)),
        (DropPlace::Beside(Side::Left), (0., 0.), (500., 800.)),
        (DropPlace::Beside(Side::Right), (500., 0.), (500., 800.)),
        (DropPlace::Beside(Side::Above), (0., 0.), (1000., 400.)),
        (DropPlace::Beside(Side::Below), (0., 400.), (1000., 400.)),
    ] {
        let window = size(px(1000.), px(800.));
        let mut driver = Driver::open(window, Preference::Auto, move |_, _| Dropping(place));
        let shown = driver.find(&DROP_PREVIEW).expect("it is there");
        let bounds = Bounds {
            origin: point(px(origin.0), px(origin.1)),
            size: size(px(extent.0), px(extent.1)),
        };
        assert_eq!(shown, bounds, "{place:?}");
    }
}
