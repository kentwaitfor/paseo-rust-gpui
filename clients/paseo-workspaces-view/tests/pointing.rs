//! What the mouse and the keyboard do to a row: when it opens, and when it has its card.

#[allow(dead_code, reason = "the other tests use the rest")]
mod sample;

use std::time::Duration;

use gpui::{
    Entity, Modifiers, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, Pixels,
    PlatformInput, Point, ScrollDelta, ScrollEvent, point, px,
};
use paseo_ui::driver::Driver;
use paseo_ui::names::Name;
use paseo_ui::overlay::Overlay;
use paseo_workspaces::{Grouping, HostId, WorkspaceKey};
use paseo_workspaces_view::{ListEvent, names};
use sample::{App, look, started};

/// How long a card stays after the mouse left, and then fades.
const GONE: Duration = Duration::from_millis(100);
const FRAME: Duration = Duration::from_millis(16);

fn workspace(id: &str) -> WorkspaceKey {
    WorkspaceKey {
        host: HostId("srv_parity".into()),
        id: id.into(),
    }
}

fn row(id: &str) -> Name {
    names::row(&workspace(id))
}

struct Try {
    driver: Driver,
    app: Entity<App>,
}

impl Try {
    fn open() -> Self {
        let (driver, app) = started(&look("projects"));
        Self { driver, app }
    }

    fn events(&mut self) -> Vec<ListEvent> {
        let app = self.app.clone();
        self.driver
            .update(|_, cx| app.update(cx, |app, _| std::mem::take(&mut app.events)))
    }

    fn middle(&mut self, name: &Name) -> Point<Pixels> {
        self.driver.find(name).expect("it is there").center()
    }

    fn send(&mut self, event: PlatformInput) {
        self.driver.update(|window, cx| {
            window.dispatch_event(event, cx);
        });
        self.driver.wait(FRAME);
    }

    fn down(&mut self, position: Point<Pixels>, button: MouseButton) {
        self.driver.move_mouse(position);
        self.driver.wait(FRAME);
        self.send(PlatformInput::MouseDown(MouseDownEvent {
            button,
            position,
            modifiers: Modifiers::default(),
            click_count: 1,
            first_mouse: false,
        }));
    }

    fn drag_to(&mut self, position: Point<Pixels>) {
        self.send(PlatformInput::MouseMove(MouseMoveEvent {
            position,
            pressed_button: Some(MouseButton::Left),
            modifiers: Modifiers::default(),
        }));
    }

    fn up(&mut self, position: Point<Pixels>, button: MouseButton) {
        self.send(PlatformInput::MouseUp(MouseUpEvent {
            button,
            position,
            modifiers: Modifiers::default(),
            click_count: 1,
        }));
    }

    fn point_at(&mut self, id: &str) {
        self.driver.hover(&row(id));
        self.driver.wait(FRAME);
    }

    /// To the middle of the window, with time for a card to go.
    fn point_away(&mut self) {
        self.driver.move_mouse(point(px(900.), px(700.)));
        self.settle();
    }

    /// As when something opens or closes.
    fn redraw(&mut self) {
        self.driver.update(|window, _| window.refresh());
        self.settle();
    }

    fn settle(&mut self) {
        for _ in 0..3 {
            self.driver.wait(GONE);
        }
    }

    /// Whether there is a card, and beside which row.
    fn has_card(&mut self, id: &str) -> bool {
        let own = self.driver.find(&row(id)).expect("it is there");
        let card = self.driver.find(&names::CARD);
        card.is_some_and(|card| (card.top() - own.top()).abs() < px(2.))
    }

    fn has_any(&mut self) -> bool {
        self.driver.find(&names::CARD).is_some()
    }
}

#[test]
fn a_row_opens_as_soon_as_the_mouse_is_down_on_it() {
    for grouping in [Grouping::Project, Grouping::State] {
        let mut own = Try::open();
        let app = own.app.clone();
        own.driver.update(|_, cx| {
            app.update(cx, |app, cx| {
                app.arrangement.group_by(grouping);
                app.show(cx);
            });
        });
        own.driver.wait(FRAME);

        let place = own.middle(&row("w3"));
        own.down(place, MouseButton::Right);
        assert_eq!(own.events(), [], "the menu is no reason to open it");
        own.up(place, MouseButton::Right);
        own.driver.press("escape");
        own.settle();
        assert_eq!(own.events(), []);
        assert!(own.driver.has_focus(&row("w3")), "it has the keyboard now");

        own.point_at("w4");
        let kebab = own.middle(&names::kebab(&workspace("w4")));
        own.down(kebab, MouseButton::Left);
        assert_eq!(own.events(), [], "nor is a button in it");
        own.up(kebab, MouseButton::Left);
        own.driver.press("escape");
        own.settle();
        assert_eq!(own.events(), []);

        let place = own.middle(&row("w3"));
        own.down(place, MouseButton::Left);
        assert_eq!(own.events(), [ListEvent::Open(workspace("w3"))]);
        own.up(place, MouseButton::Left);
        assert_eq!(own.events(), [], "to let go adds nothing");
    }
}

#[test]
fn the_card_of_a_row_that_was_pressed_goes_with_the_mouse() {
    let mut own = Try::open();
    own.point_at("w4");
    own.driver.click(&row("w4"));
    own.settle();
    assert!(own.has_card("w4"));
    own.point_away();
    assert!(!own.has_any());
}

#[test]
fn only_the_row_where_the_mouse_rests_has_a_card() {
    let mut own = Try::open();
    for _ in 0..3 {
        for id in ["w5", "w4", "w3"] {
            own.driver.hover(&row(id));
            own.driver.wait(Duration::from_millis(5));
        }
        own.settle();
        assert!(own.has_card("w3"));
    }
}

#[test]
fn the_card_follows_the_keyboard() {
    let mut own = Try::open();
    let focus = |own: &mut Try| {
        for _ in 0..60 {
            own.driver.press("tab");
            if own.driver.has_focus(&row("w4")) {
                own.settle();
                return;
            }
        }
        panic!("the keyboard does not get there");
    };
    focus(&mut own);
    assert!(own.has_card("w4"));
    own.point_away();
    assert!(own.has_card("w4"), "the keyboard is still there");
    own.driver.press("escape");
    own.settle();
    assert!(!own.has_any());

    focus(&mut own);
    assert!(own.has_card("w4"));
    own.driver.press("tab");
    own.settle();
    assert!(!own.has_card("w4"));
}

#[test]
fn a_row_that_is_moved_has_no_card_until_the_mouse_comes_back() {
    let mut own = Try::open();
    let (from, to) = (own.middle(&row("w1")), own.middle(&row("w2")));
    own.point_at("w1");
    assert!(own.has_card("w1"));
    own.down(from, MouseButton::Left);
    for step in 1..=6 {
        own.drag_to(from + (to - from) * (step as f32 / 6.));
    }
    own.settle();
    assert!(!own.has_any());
    own.up(to, MouseButton::Left);
    own.point_away();
    assert!(!own.has_any());
    own.point_at("w1");
    assert!(own.has_card("w1"));
}

#[test]
fn a_card_goes_when_the_list_scrolls() {
    let mut own = Try::open();
    own.driver.resize(gpui::size(px(1200.), px(500.)));
    own.point_at("w1");
    assert!(own.has_card("w1"));
    let position = own.middle(&row("w1"));
    own.send(PlatformInput::Scroll(ScrollEvent {
        position,
        delta: ScrollDelta::Pixels(point(px(0.), px(-60.))),
        ..ScrollEvent::default()
    }));
    assert!(!own.has_card("w1"));
}

#[test]
fn a_card_does_not_lie_over_what_opens() {
    let mut own = Try::open();
    own.point_at("w4");
    assert!(own.has_card("w4"));
    let open = own.driver.update(|_, cx| Overlay::new(cx));
    own.redraw();
    assert!(!own.has_any());
    drop(open);
    own.redraw();
    assert!(
        !own.has_any(),
        "as in the original, until the mouse comes again"
    );
    own.point_away();
    own.point_at("w4");
    assert!(own.has_card("w4"));
}
