//! The sheet for adding a project, used without a window. Places are the original's, measured in
//! its web app by `compare/adding-pictures.ts`.

use std::cell::RefCell;
use std::rc::Rc;
use std::time::Duration;

use gpui::prelude::*;
use gpui::{Bounds, Context, Entity, Pixels, Size, Window, point, px, size};
use paseo_ui::driver::Driver;
use paseo_ui::icon::Icon;
use paseo_ui::names::Name;
use paseo_ui::shell::Shell;
use paseo_ui::theme::Preference;
use paseo_ui::window_buttons::WindowButtons;
use paseo_workspaces::HostId;
use paseo_workspaces::adding::{Abilities, Answer, Repository, Target, Wish};
use paseo_workspaces_view::new_workspace::{Daemon, Link};
use paseo_workspaces_view::{AddProject, AddProjectEvent, Asks, Home, names};

const DESKTOP: Size<Pixels> = size(px(1200.), px(800.));
const PHONE: Size<Pixels> = size(px(390.), px(800.));
const COMMAND: &str = if cfg!(target_os = "macos") {
    "cmd"
} else {
    "ctrl"
};

const ALL: Abilities = Abilities {
    adds: true,
    browses: false,
    clones: true,
    searches_repositories: true,
    creates_folders: true,
};

fn target(can: Abilities) -> Target {
    Target {
        id: HostId("one".into()),
        name: "one".into(),
        is_online: true,
        can,
    }
}

fn home(target: Target) -> Home {
    let link = if target.is_online {
        Link::Online
    } else {
        Link::Offline
    };
    Home {
        machine: Daemon {
            id: target.id.0.clone(),
            label: target.name.clone().into(),
            icon: Icon::Server,
            link,
            way: None,
        },
        projects: vec!["/src/repo".into()],
        last_location: None,
        target,
    }
}

struct Try {
    driver: Driver,
    sheet: Entity<AddProject>,
    asked: Rc<RefCell<Vec<AddProjectEvent>>>,
}

impl Try {
    fn open(window: Size<Pixels>, targets: Vec<Target>) -> Self {
        let mut shell = None;
        let mut driver = Driver::open(window, Preference::Auto, |window, cx| {
            shell = Some(cx.entity());
            let mut shell = Shell::new(window, cx);
            shell.set_window_buttons(WindowButtons::Outside, cx);
            shell.start(cx);
            shell
        });
        let shell = shell.expect("it was made");
        let asked = Rc::new(RefCell::new(vec![]));
        let heard = asked.clone();
        let sheet = driver.update(|window, cx| {
            let sheet = cx.new(|cx| {
                let homes = targets.into_iter().map(home).collect();
                AddProject::new(homes, None, window, cx)
            });
            cx.subscribe(&sheet, move |_, event: &AddProjectEvent, _| {
                heard.borrow_mut().push(event.clone());
            })
            .detach();
            shell.update(cx, |shell, cx| {
                shell.open_sheet(names::ADDING, sheet.clone(), window, cx);
            });
            sheet
        });
        let mut this = Self {
            driver,
            sheet,
            asked,
        };
        this.settle();
        this
    }

    fn settle(&mut self) {
        for _ in 0..60 {
            self.driver.wait(Duration::from_millis(16));
        }
    }

    fn update(
        &mut self,
        change: impl FnOnce(&mut AddProject, &mut Window, &mut Context<AddProject>),
    ) {
        let sheet = self.sheet.clone();
        self.driver
            .update(|window, cx| sheet.update(cx, |sheet, cx| change(sheet, window, cx)));
        self.driver.wait(Duration::ZERO);
    }

    /// Answers every search for folders so far.
    fn find(&mut self, paths: &[&str]) {
        let asked = self.asked.take();
        let found: Vec<String> = paths.iter().map(ToString::to_string).collect();
        for event in asked {
            if let AddProjectEvent::FindFolders(asks, question) = event {
                let answer = Answer::Found(found.clone(), None);
                self.update(|sheet, window, cx| {
                    sheet.show_folders(asks, question, answer, window, cx);
                });
            }
        }
        self.settle();
    }

    /// Answers every search for repositories so far with three of them.
    fn find_repositories(&mut self) {
        let one = |id: &str, name: &str, about: &str| {
            let address = format!("https://github.com/parity/{name}");
            Repository::found(id.into(), name.into(), address, Some(about.into()))
        };
        let found = vec![
            one("1", "parity/alphabet", "All letters"),
            one("2", "parity/secret-letters", "Some letters"),
            one("3", "parity/no-words", ""),
        ];
        for event in self.asked.take() {
            if let AddProjectEvent::FindRepositories(question) = event {
                let answer = Answer::Found(found.clone(), None);
                self.update(|sheet, window, cx| {
                    sheet.show_repositories(question, answer, window, cx);
                });
            }
        }
        self.settle();
    }

    /// What it wants to be done, once.
    fn wish(&mut self) -> Option<Wish> {
        let mut wishes = self
            .asked
            .take()
            .into_iter()
            .filter_map(|event| match event {
                AddProjectEvent::Submit(_, _, wish) => Some(wish),
                _ => None,
            });
        let wish = wishes.next();
        assert_eq!(wishes.next(), None);
        wish
    }

    fn is_there(&mut self, name: &Name) -> bool {
        self.driver.find(name).is_some()
    }

    #[track_caller]
    fn assert_places(&mut self, places: &[(Name, [f32; 4])]) {
        for (name, [x, y, width, height]) in places {
            let found = self.driver.find(name).expect("an element");
            let place = Bounds::new(point(px(*x), px(*y)), size(px(*width), px(*height)));
            let near = |one: Pixels, two: Pixels| (one - two).abs() <= px(0.5);
            let fits = near(found.left(), place.left())
                && near(found.top(), place.top())
                && near(found.right(), place.right())
                && near(found.bottom(), place.bottom());
            assert!(fits, "{name:?} is at {found:?}, not at {place:?}");
        }
    }
}

fn frame() -> Name {
    Name::of(names::ADDING_FIELD.as_str(), "container")
}

#[test]
fn everything_is_where_the_original_has_it() {
    let mut app = Try::open(DESKTOP, vec![target(ALL)]);
    app.find(&[]);
    app.assert_places(&[
        (names::ADDING_WAYS, [365., 210., 470., 32.]),
        (names::ADDING_EXISTING, [367., 212., 154., 28.]),
        (names::ADDING_CLONE, [523., 212., 154., 28.]),
        (names::ADDING_NEW_FOLDER, [679., 212., 154., 28.]),
        (frame(), [365., 258., 470., 32.]),
        (names::adding_folder("/src/repo"), [366., 303., 468., 58.]),
    ]);
    // Its width is that of its text.
    let submit = app.driver.find(&names::ADDING_SUBMIT).expect("a button");
    assert_eq!((submit.top(), submit.bottom()), (px(635.), px(667.)));
    assert_eq!(submit.right(), px(835.));

    app.driver.click(&names::ADDING_CLONE);
    app.settle();
    app.find_repositories();
    app.assert_places(&[
        (names::ADDING_RESULTS, [366., 303., 468., 175.]),
        (names::adding_repository("1"), [366., 303., 468., 58.]),
        (names::adding_repository("2"), [366., 361., 468., 59.]),
        (names::adding_repository("3"), [366., 420., 468., 58.]),
        (names::ADDING_LOCATION, [365., 542., 470., 56.]),
    ]);
}

/// The sheet of a phone slides, so places are told from its first control.
#[test]
fn a_phone_has_it_all_in_one_column() {
    let mut app = Try::open(PHONE, vec![target(ALL)]);
    app.find(&[]);
    app.driver.click(&names::ADDING_CLONE);
    app.settle();
    app.find_repositories();
    let ways = app.driver.find(&names::ADDING_WAYS).expect("the ways");
    let top = f32::from(ways.top());
    app.assert_places(&[
        (names::ADDING_WAYS, [24., top, 342., 44.]),
        (frame(), [24., top + 60., 342., 44.]),
        (names::adding_repository("1"), [25., top + 117., 340., 58.]),
        (names::ADDING_LOCATION, [24., top + 458., 342., 56.]),
        (names::ADDING_SUBMIT, [24., top + 551., 342., 44.]),
    ]);
}

#[test]
fn the_keys_choose_a_way_and_a_folder() {
    let mut app = Try::open(DESKTOP, vec![target(ALL)]);
    app.driver.type_text("al");
    app.settle();
    app.find(&["/src/alphabet", "/src/alpine"]);
    app.driver.press("down enter");
    let wanted = Wish::Open {
        path: "/src/alpine".into(),
    };
    assert_eq!(app.wish(), Some(wanted));
    // It waits, and nothing can be chosen twice.
    app.driver.press("enter");
    assert_eq!(app.wish(), None);

    let mut app = Try::open(DESKTOP, vec![target(ALL)]);
    app.driver.press(&format!("{COMMAND}-3"));
    app.settle();
    assert!(app.driver.has_focus(&names::ADDING_FIELD));
    app.driver.type_text("a/b");
    app.driver.press("enter");
    assert_eq!(app.wish(), None);
    app.driver.press("backspace backspace enter");
    let Some(Wish::Create { name, .. }) = app.wish() else {
        panic!("it makes a folder");
    };
    assert_eq!(name, "a");
}

#[test]
fn a_new_folder_goes_where_the_user_says() {
    let mut app = Try::open(DESKTOP, vec![target(ALL)]);
    app.driver.click(&names::ADDING_NEW_FOLDER);
    app.settle();
    app.driver.type_text("beta");
    app.driver.click(&names::ADDING_LOCATION);
    app.settle();
    app.asked.take();
    app.driver.type_text("/elsewhere");
    app.settle();
    let searches = app.asked.borrow().iter().any(|event| {
        matches!(event, AddProjectEvent::FindFolders(Asks::Location, question)
            if question.text == "/elsewhere")
    });
    assert!(searches, "{:?}", app.asked);
    app.driver.press("enter");
    app.settle();
    app.asked.take();
    app.driver.click(&names::ADDING_SUBMIT);
    let wanted = Wish::Create {
        name: "beta".into(),
        location: "/elsewhere".into(),
    };
    assert_eq!(app.wish(), Some(wanted));
}

/// The list of folders is open above the sheet.
#[test]
fn escape_closes_one_thing_at_a_time() {
    let mut app = Try::open(DESKTOP, vec![target(ALL)]);
    app.driver.click(&names::ADDING_NEW_FOLDER);
    app.settle();
    app.driver.click(&names::ADDING_LOCATION);
    app.settle();
    app.driver.press("escape");
    app.settle();
    assert!(app.is_there(&names::ADDING_LOCATION));
    app.driver.press("escape");
    app.settle();
    assert!(!app.is_there(&names::ADDING_LOCATION));
}

#[test]
fn a_failure_is_told_and_gone_with_the_next_try() {
    let mut app = Try::open(DESKTOP, vec![target(ALL)]);
    app.find(&[]);
    app.driver.press("enter");
    let asked = app.asked.take();
    let [AddProjectEvent::Submit(_, attempt, _)] = &asked[..] else {
        panic!("{asked:?}");
    };
    let attempt = *attempt;
    app.update(|sheet, window, cx| sheet.fail(attempt, "No such folder".into(), window, cx));
    assert!(app.is_there(&names::ADDING_PROBLEM));
    app.driver.click(&names::ADDING_SUBMIT);
    assert!(app.wish().is_some());
    assert!(!app.is_there(&names::ADDING_PROBLEM));
}

#[test]
fn only_an_app_beside_its_daemon_browses() {
    let mut app = Try::open(DESKTOP, vec![target(ALL)]);
    assert!(!app.is_there(&names::ADDING_BROWSE));
    let can = Abilities {
        browses: true,
        ..ALL
    };
    let mut app = Try::open(DESKTOP, vec![target(can)]);
    app.asked.take();
    app.driver.click(&names::ADDING_BROWSE);
    assert!(app.asked.take().contains(&AddProjectEvent::Browse));
    app.update(|sheet, window, cx| sheet.browsed(Ok(Some("/chosen".into())), window, cx));
    let wanted = Wish::Open {
        path: "/chosen".into(),
    };
    assert_eq!(app.wish(), Some(wanted));
}

#[test]
fn without_a_daemon_it_offers_to_add_one() {
    let mut app = Try::open(DESKTOP, vec![]);
    assert!(!app.is_there(&names::ADDING_WAYS));
    app.driver.click(&names::ADDING_ADD_HOST);
    app.settle();
    assert_eq!(app.asked.take(), [AddProjectEvent::AddHost]);
    assert!(!app.is_there(&names::ADDING_ADD_HOST));
}
