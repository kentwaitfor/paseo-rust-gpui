//! Uses the scripts of a workspace as a person would.

use std::cell::RefCell;
use std::rc::Rc;
use std::time::Duration;

use gpui::prelude::*;
use gpui::{Context, Entity, Pixels, Size, Window, div, px, size};
use paseo_ui::driver::Driver;
use paseo_ui::names::Name;
use paseo_ui::theme::Preference;
use paseo_workspaces::{Link, Script, Stage};
use paseo_workspaces_view::names::{self, script_button};
use paseo_workspaces_view::{HeaderView, Scripts, ScriptsEvent, SwitcherView};

const WIDE: Size<Pixels> = size(px(1200.), px(800.));
const PHONE: Size<Pixels> = size(px(390.), px(844.));

struct Page(Entity<HeaderView>);

impl Render for Page {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div().w_full().h(px(36.)).child(self.0.clone())
    }
}

struct Person {
    driver: Driver,
    header: Entity<HeaderView>,
    heard: Rc<RefCell<Vec<ScriptsEvent>>>,
}

impl Person {
    fn new(size: Size<Pixels>, scripts: Scripts) -> Self {
        let made = Rc::new(RefCell::new(None));
        let heard = Rc::<RefCell<Vec<_>>>::default();
        let (out, events) = (made.clone(), Rc::clone(&heard));
        let driver = Driver::open(size, Preference::Auto, move |_, cx| {
            let switcher = cx.new(SwitcherView::new);
            let header = cx.new(|cx| HeaderView::new(switcher, cx));
            let view = header.read(cx).scripts().clone();
            cx.subscribe(&view, move |_: &mut Page, _, event: &ScriptsEvent, _| {
                events.borrow_mut().push(event.clone());
            })
            .detach();
            out.replace(Some(header.clone()));
            Page(header)
        });
        let header = made.take().expect("it was made");
        let mut own = Self {
            driver,
            header,
            heard,
        };
        own.show(scripts);
        own
    }

    fn at_menu(scripts: Scripts) -> Self {
        let mut own = Self::new(WIDE, scripts);
        own.driver.click(&names::SCRIPTS_BUTTON);
        own
    }

    fn show(&mut self, scripts: Scripts) {
        let header = self.header.clone();
        self.driver.update(|_, cx| {
            let view = header.read(cx).scripts().clone();
            view.update(cx, |view, cx| view.show(scripts, cx));
        });
    }

    fn is_there(&mut self, name: &Name) -> bool {
        self.driver.find(name).is_some()
    }

    fn buttons(&mut self, script: &str) -> Vec<&'static str> {
        let all = ["open", "view", "restart", "stop", "start", "copy"];
        let mut there = all.to_vec();
        there.retain(|button| self.is_there(&script_button(button, script)));
        there
    }
}

fn link() -> Link {
    Link {
        label: "localhost:3000".into(),
        url: "http://localhost:3000".into(),
    }
}

fn service() -> Script {
    Script {
        name: "web".into(),
        is_service: true,
        stage: Stage::Running {
            is_healthy: Some(true),
            terminal: Some("t".into()),
            link: Some(link()),
        },
    }
}

fn stopped(name: &str, exit_code: Option<i64>) -> Script {
    Script {
        name: name.into(),
        is_service: false,
        stage: Stage::Stopped { exit_code },
    }
}

fn scripts(all: Vec<Script>) -> Scripts {
    Scripts {
        all,
        ..Scripts::default()
    }
}

#[test]
fn only_a_wide_window_with_scripts_has_the_button() {
    for (size, all, is_there) in [
        (WIDE, vec![service()], true),
        (WIDE, vec![], false),
        (PHONE, vec![service()], false),
    ] {
        let mut own = Person::new(size, scripts(all));
        assert_eq!(own.is_there(&names::SCRIPTS_BUTTON), is_there);
    }
}

/// The sizes are those of the original's style sheet.
#[test]
fn the_menu_hangs_below_the_end_of_its_button() {
    let mut own = Person::at_menu(scripts(vec![service(), stopped("test", None)]));
    let button = own.driver.find(&names::SCRIPTS_BUTTON).unwrap();
    assert_eq!(button.size, size(px(16. + 14. + 4. + 16. + 2.), px(26.)));
    let menu = own.driver.find(&names::SCRIPTS_MENU).unwrap();
    assert_eq!(menu.size.width, px(220.));
    let rows = ["web", "test"].map(|name| own.driver.find(&names::script(name)).unwrap());
    assert_eq!(rows[0].top() - menu.top(), px(5.));
    assert_eq!(
        rows.map(|row| row.size.height),
        [28. + 2. + 19., 28.].map(px)
    );

    let long = "a name that has no room in a menu that is only so wide";
    own.show(scripts(vec![stopped(long, Some(1))]));
    let menu = own.driver.find(&names::SCRIPTS_MENU).unwrap();
    assert_eq!(menu.size.width, px(300.));
    let run = own.driver.find(&script_button("start", long)).unwrap();
    assert_eq!(menu.right() - run.right(), px(13.));
}

#[test]
fn what_can_be_done_depends_on_what_a_script_does() {
    let mut own = Person::at_menu(scripts(vec![service(), stopped("test", None)]));
    let all = ["open", "view", "restart", "stop", "copy"];
    assert_eq!(own.buttons("web"), all);
    assert_eq!(own.buttons("test"), ["start"]);
    // The menu follows while it is open.
    let mut starting = service();
    starting.stage = Stage::Running {
        is_healthy: None,
        terminal: None,
        link: None,
    };
    own.show(scripts(vec![starting]));
    assert_eq!(own.buttons("web"), ["restart", "stop"]);
}

#[test]
fn a_press_says_what_the_user_wants() {
    let web = || "web".to_owned();
    for (button, event, stays_open) in [
        ("view", ScriptsEvent::View("t".into()), true),
        ("restart", ScriptsEvent::Restart(web()), true),
        ("stop", ScriptsEvent::Stop(web()), true),
        ("open", ScriptsEvent::Open(link()), false),
        ("copy", ScriptsEvent::Copy(link()), false),
    ] {
        let mut own = Person::at_menu(scripts(vec![service()]));
        own.driver.click(&script_button(button, "web"));
        assert_eq!(*own.heard.borrow(), [event]);
        assert_eq!(own.is_there(&names::SCRIPTS_MENU), stays_open, "{button}");
    }
}

#[test]
fn a_press_waits_for_the_one_before() {
    let all = vec![service(), stopped("test", None)];
    let mut own = Person::at_menu(Scripts {
        all: all.clone(),
        is_starting: true,
        is_stopping: true,
    });
    let presses = [("web", "restart"), ("web", "stop"), ("test", "start")];
    for (script, button) in presses {
        own.driver.click(&script_button(button, script));
    }
    assert!(own.heard.borrow().is_empty());
    own.show(scripts(all));
    for (script, button) in presses {
        own.driver.click(&script_button(button, script));
    }
    assert_eq!(own.heard.borrow().len(), 3);
}

#[test]
fn the_button_after_a_press_waits_for_the_mouse_with_its_tooltip() {
    let long = Duration::from_secs(1);
    let mut own = Person::at_menu(scripts(vec![service()]));
    let (stop, run) = (script_button("stop", "web"), script_button("start", "web"));
    let tooltip = |button: &Name| Name::of(button.as_str(), "tooltip");
    own.driver.hover(&stop);
    own.driver.wait(long);
    assert!(own.is_there(&tooltip(&stop)));
    own.driver.click(&stop);
    own.show(scripts(vec![stopped("web", None)]));
    own.driver.hover(&run);
    own.driver.wait(long);
    assert!(own.is_there(&run));
    assert!(!own.is_there(&tooltip(&run)));
    own.driver.hover(&names::SCRIPTS_BUTTON);
    own.driver.hover(&run);
    own.driver.wait(long);
    assert!(own.is_there(&tooltip(&run)));
}

#[test]
fn escape_closes_the_menu() {
    let mut own = Person::at_menu(scripts(vec![service()]));
    own.driver.press("escape");
    assert!(!own.is_there(&names::SCRIPTS_MENU));
}
